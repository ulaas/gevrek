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

/// One workspace as the panel shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct Tab {
    /// What the workspace is known by to the window manager (what a
    /// command names it by). It stays when the workspace is renamed.
    pub name: String,
    /// What stands on its button: its title, or its name where it has
    /// none (its number where that is only a placeholder).
    pub label: String,
    /// The configuration has it for this display (one it has not is
    /// there for the moment, and goes when it is left empty).
    pub configured: bool,
    /// It is the one the display shows.
    pub shown: bool,
    pub windows: usize,
    /// A window of it asks for attention.
    pub urgent: bool,
}

/// One window of the shown workspace, as the taskbar shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct Task {
    pub id: u64,
    pub title: String,
    pub class: String,
    /// What its picture is looked for by: the one its program gave the
    /// window itself (a name, or a file's path), else the program's own
    /// (see [`task_icon`]). Empty: no picture, the words alone.
    pub icon: String,
    /// It is the one its workspace gives the keyboard to.
    pub focused: bool,
    /// Its workspace is the one the display shows.
    pub shown: bool,
    /// The person minimized it: its button is drawn apart from the
    /// others (`task_look`), and a press brings it back.
    pub minimized: bool,
    /// It floats (is not in the layout): only such a window can be kept
    /// on top.
    pub floating: bool,
    /// It is kept above the other windows (always on top): its button
    /// has a sign of that in its corner.
    pub on_top: bool,
    /// It asks for attention (its program wants the person to look): its
    /// button bounces, then glows, until it has the keyboard.
    pub urgent: bool,
    /// What it says of the program it belongs to (to find its pin).
    pub facts: gevrek_system::pins::Facts,
    /// The installed program it belongs to, by id, where the shell found
    /// one (see `crate::pins`); empty otherwise.
    pub app: String,
}

/// What a window's picture is looked for by. The picture its program
/// gave the window itself comes first. Else the program's own: on Linux
/// by what the program calls itself (the name its icon has in the icon
/// theme), on Windows by its file (whose icon the system draws: the
/// window manager names the whole path there as the window's own
/// picture, and the name alone is only what is left without it).
pub fn task_icon(own: &str, app_id: &str, class: &str, exe: &str) -> String {
    if !own.is_empty() {
        return own.to_string();
    }
    if cfg!(target_os = "windows") {
        return exe.to_string();
    }
    let _ = exe;
    if app_id.is_empty() { class } else { app_id }.to_string()
}

/// How a window's picture stands with the taskbar.
#[derive(Clone)]
enum TaskPicture {
    /// It is being looked for (off the drawing thread).
    Looking,
    None,
    Found(std::sync::Arc<gevrek_system::icons::Picture>),
}

/// The colour a program's picture is drawn with: in the panel's one
/// colour for them where it has one (`icon_tint`), times what it would be.
fn tinted(ink: &Ink, colour: egui::Color32) -> egui::Color32 {
    match ink.tint {
        Some(tint) => tint * colour,
        None => colour,
    }
}

/// A picture's pixels (RGBA) grey, light where they were light, as
/// see-through as they were: drawn with a colour, the picture in that
/// colour alone.
pub fn greyed(pixels: &[u8]) -> Vec<u8> {
    pixels
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|pixel| {
            let light = 0.299 * f32::from(pixel[0])
                + 0.587 * f32::from(pixel[1])
                + 0.114 * f32::from(pixel[2]);
            // (Never darker than a third: a dark part stays to be seen.)
            let grey = (85.0 + light * 170.0 / 255.0).round().clamp(0.0, 255.0) as u8;
            [grey, grey, grey, pixel[3]]
        })
        .collect()
}

/// The pictures of windows, by what they were looked for by: found once
/// for the whole program, on a thread of their own.
fn task_pictures() -> &'static std::sync::Mutex<std::collections::HashMap<String, TaskPicture>> {
    static PICTURES: std::sync::OnceLock<
        std::sync::Mutex<std::collections::HashMap<String, TaskPicture>>,
    > = std::sync::OnceLock::new();
    PICTURES.get_or_init(Default::default)
}

/// The side a window's picture is looked for at, in pixels: enough for a
/// panel on a display scaled to twice its size.
const TASK_PICTURE: u32 = 40;

/// The picture of a window for its button in the taskbar, when there is
/// one and it was found; while it is looked for the button has its words
/// alone, and is drawn again a moment later.
fn task_picture(context: &egui::Context, name: &str, grey: bool) -> Option<egui::TextureHandle> {
    if name.is_empty() {
        return None;
    }
    let now = || {
        let mut known = task_pictures()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        match known.get(name) {
            Some(state) => state.clone(),
            None => {
                known.insert(name.to_string(), TaskPicture::Looking);
                let wanted = name.to_string();
                let spawned = std::thread::Builder::new()
                    .name("gevrek-task-icon".to_string())
                    .spawn(move || {
                        let found = look_for_picture(&wanted);
                        // (Said when asked to: the desktop check reads it.)
                        log::debug!(
                            "the taskbar's picture for {wanted:?} was found={}",
                            found.is_some()
                        );
                        task_pictures()
                            .lock()
                            .unwrap_or_else(|poisoned| poisoned.into_inner())
                            .insert(
                                wanted,
                                found.map_or(TaskPicture::None, |picture| {
                                    TaskPicture::Found(std::sync::Arc::new(picture))
                                }),
                            );
                    });
                if spawned.is_err() {
                    known.insert(name.to_string(), TaskPicture::None);
                }
                TaskPicture::Looking
            }
        }
    };
    let state = crate::patience::waited(context, || {
        let state = now();
        (!matches!(state, TaskPicture::Looking)).then_some(state)
    })
    .unwrap_or(TaskPicture::Looking);
    match state {
        TaskPicture::None => None,
        TaskPicture::Looking => {
            context.request_repaint_after(std::time::Duration::from_millis(150));
            None
        }
        TaskPicture::Found(picture) => {
            let id = egui::Id::unique(("task-picture", name, grey));
            let kept: Option<egui::TextureHandle> = context.data(|data| data.get_temp(id));
            Some(kept.unwrap_or_else(|| {
                // (Grey, to be drawn in one colour.)
                let pixels = if grey {
                    greyed(&picture.pixels)
                } else {
                    picture.pixels.clone()
                };
                let image = egui::ColorImage::from_rgba_unmultiplied(
                    [picture.width as usize, picture.height as usize],
                    &pixels,
                );
                let texture = context.load_texture(
                    format!("task-{name}{}", if grey { "-grey" } else { "" }),
                    image,
                    egui::TextureOptions::LINEAR,
                );
                context.data_mut(|data| data.insert_temp(id, texture.clone()));
                texture
            }))
        }
    }
}

/// Look for a picture by its name, or read it from the file that is named.
fn look_for_picture(name: &str) -> Option<gevrek_system::icons::Picture> {
    #[cfg(target_os = "linux")]
    {
        if name.starts_with('/') {
            return gevrek_system::icons::load(std::path::Path::new(name), TASK_PICTURE);
        }
        // (By the program's name, or by its application's entry.)
        gevrek_system::icons::picture_of_app(name, TASK_PICTURE)
    }
    #[cfg(not(target_os = "linux"))]
    gevrek_system::icons::picture(name, TASK_PICTURE)
}

/// What stands on a window's button in the taskbar: its title, cut where
/// it is long; its program's name where it has no title.
pub fn task_label(task: &Task) -> String {
    const LETTERS: usize = 24;
    let words = if task.title.trim().is_empty() {
        task.class.trim()
    } else {
        task.title.trim()
    };
    if words.chars().count() <= LETTERS {
        words.to_string()
    } else {
        let start: String = words.chars().take(LETTERS - 1).collect();
        format!("{}…", start.trim_end())
    }
}

/// What the panel of one display shows.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct View {
    pub tabs: Vec<Tab>,
    pub layout: String,
    /// The shown workspace does not tile its windows.
    pub floating: bool,
    /// The title of the focused window on the shown workspace.
    pub title: String,
    /// The display has the keyboard's window.
    pub focused: bool,
    /// The display, as the window manager and the configuration name it.
    pub place: gevrek_model::settings::DisplayRef,
    /// The windows of the shown workspace, in the order the state has
    /// them (the taskbar's buttons).
    pub tasks: Vec<Task>,
    /// The windows of every workspace of the display, workspace by
    /// workspace (the taskbar's buttons where it is set to show all).
    pub all_tasks: Vec<Task>,
    /// The canvas of the shown workspace, where it is a space.
    pub map: Option<crate::canvas_map::CanvasMap>,
    /// The panel stands beside the display's notch: where the camera's
    /// housing begins and ends along it, in points. Nothing stands there.
    pub camera: Option<(f32, f32)>,
}

/// The notch of a display (its camera's housing), in logical pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Notch {
    /// How high the room beside it is.
    pub height: u32,
    /// Where it begins and ends, from the display's left.
    pub from: f32,
    pub to: f32,
}

/// The notch of this display of the state (none: it has none, or its
/// picture begins below it).
pub fn notch_of(monitor: &Value) -> Option<Notch> {
    let notch = &monitor["notch"];
    let scale = monitor["scale"]
        .as_f64()
        .filter(|scale| scale.is_finite() && *scale >= 0.5)
        .unwrap_or(1.0);
    let points = |key: &str| Some(notch[key].as_f64()? / scale);
    let (height, left) = (points("height")?, points("left").unwrap_or(0.0));
    let width = points("width").unwrap_or(0.0);
    (height > 0.0).then(|| Notch {
        height: height.ceil() as u32,
        from: left as f32,
        to: (left + width) as f32,
    })
}

/// How far from a display's left the panel `id` begins: the panels down
/// that side which come before it keep their room.
pub fn begins_at<'a>(panels: impl IntoIterator<Item = &'a PanelProfile>, id: &str) -> f32 {
    panels
        .into_iter()
        .take_while(|panel| panel.id != id)
        .filter(|panel| panel.edge == PanelEdge::Left)
        .map(|panel| panel.reserved() as f32)
        .sum()
}

/// Something the window manager has to tell its user.
#[derive(Debug, Clone, PartialEq)]
pub struct Notice {
    /// What the window manager knows it by: the same for as long as the
    /// notice holds, so that it is told once.
    pub id: String,
    pub title: String,
    pub text: String,
}

/// The name a workspace is shown by: its own, unless that is only a
/// placeholder (`Workspace 4`, or none at all), then its number.
pub fn tab_label(name: &str, index: usize) -> String {
    let name = name.trim();
    if name.is_empty() || name.eq_ignore_ascii_case("workspace") {
        (index + 1).to_string()
    } else if let Some(number) = name
        .strip_prefix("Workspace ")
        .filter(|rest| !rest.is_empty() && rest.chars().all(|letter| letter.is_ascii_digit()))
    {
        number.to_string()
    } else {
        name.to_string()
    }
}

/// The name a display has in the window manager's state: its connector
/// where it has one (Linux), else its name (`Monitor ACM2702 (2)`).
pub fn name_of(monitor: &Value) -> Option<&str> {
    monitor["connector"]
        .as_str()
        .filter(|name| !name.is_empty())
        .or_else(|| monitor["name"].as_str())
        .filter(|name| !name.is_empty())
}

/// Read a display's part of the window manager's state. `None` when the
/// display is not in it.
///
/// The display is the one with that connector; only where none has it,
/// the one of that name. (Asked for both at once, the first display of
/// the state that answered to either was taken: a display named as
/// another's connector is would have had that other's panel.)
pub fn view(state: &Value, output: &str) -> Option<View> {
    let (index, monitor) = monitor_of(state, output)?;
    Some(view_at(monitor, Some(index)))
}

/// The display of the state that `output` means, and its place among
/// the displays: by its connector before any name.
pub fn monitor_of<'a>(state: &'a Value, output: &str) -> Option<(usize, &'a Value)> {
    let monitors = state["monitors"].as_array()?;
    let by = |key: &str| {
        monitors
            .iter()
            .enumerate()
            .find(|(_, monitor)| monitor[key].as_str() == Some(output))
    };
    by("connector").or_else(|| by("name"))
}

/// The keyboard layout in use, as the state tells it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct KeyboardLayout {
    pub short: String,
    pub name: String,
    pub index: u32,
    pub count: u32,
}

/// The keyboard layout the state names, if it names one.
pub fn keyboard_layout(state: &Value) -> Option<KeyboardLayout> {
    let told = state.get("keyboard_layout")?;
    let short = told["short"].as_str()?.to_string();
    Some(KeyboardLayout {
        name: told["name"].as_str().unwrap_or(&short).to_string(),
        short,
        index: told["index"].as_u64().unwrap_or(0) as u32,
        count: told["count"].as_u64().unwrap_or(1) as u32,
    })
}

/// The command that goes to the next keyboard layout, or the one before.
pub fn switch_keyboard_layout(next: bool) -> String {
    serde_json::json!({"command": "keyboard_layout", "target": {"kind": if next { "next" } else { "previous" }}})
        .to_string()
}

/// The windows of one workspace of the state, as the taskbar's buttons.
fn tasks_of(workspace: &Value, shown: bool) -> Vec<Task> {
    workspace["detailed_windows"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|window| !window["is_border_window"].as_bool().unwrap_or(false))
        .filter_map(|window| {
            let said = |key: &str| window[key].as_str().unwrap_or_default();
            Some(Task {
                id: window["window_id"].as_u64()?,
                title: window["title"].as_str().unwrap_or_default().to_string(),
                class: window["class"].as_str().unwrap_or_default().to_string(),
                icon: task_icon(said("icon"), said("app_id"), said("class"), said("exe")),
                focused: window["is_focused"].as_bool().unwrap_or(false),
                shown,
                minimized: window["is_minimized"].as_bool().unwrap_or(false),
                floating: window["is_floating"].as_bool().unwrap_or(false),
                on_top: window["is_always_on_top"].as_bool().unwrap_or(false),
                urgent: window["is_urgent"].as_bool().unwrap_or(false),
                facts: gevrek_system::pins::Facts::of_window(window),
                app: String::new(),
            })
        })
        .collect()
}

/// What comes of a new name typed for a workspace of a display.
#[derive(Debug, Clone)]
pub enum Renaming {
    /// It is shown by that already.
    Nothing,
    /// The configuration with the new title in it, to be given to the
    /// window manager: it shows the workspace by it at once, and has it
    /// again when it is started anew.
    Apply(Box<gevrek_model::Config>),
    /// It cannot be: why, in words for the person.
    Refused(String),
}

/// Give the workspace `name` of a display the title `new`, in a copy of
/// the configuration that runs. Only what is shown of the workspace
/// changes, and only on this display: the keys and rules that name it
/// mean it as before, and the workspaces of that name on the other
/// displays keep what they are shown by. A workspace the configuration
/// does not have for the display (one opened for the moment) is written
/// down for it with the title, so that a name given to it lasts.
pub fn renaming(
    config: Option<&gevrek_model::Config>,
    place: &gevrek_model::settings::DisplayRef,
    name: &str,
    new: &str,
) -> Renaming {
    use gevrek_model::settings::Titled;
    let Some(config) = config else {
        return Renaming::Refused(
            "The configuration is not known yet. Try again in a moment.".to_string(),
        );
    };
    if place.name().is_empty() {
        return Renaming::Refused(
            "This display has no name to write the title down for.".to_string(),
        );
    }
    let mut changed = config.clone();
    let taken = || {
        Renaming::Refused(format!(
            "Another workspace of this display is called \u{201c}{}\u{201d} already.",
            new.trim()
        ))
    };
    match changed.desktop.title_workspace_on(place, name, new) {
        Titled::Changed => Renaming::Apply(Box::new(changed)),
        Titled::Same => Renaming::Nothing,
        Titled::Taken => taken(),
        Titled::Unknown => {
            let shown = |profile: &&gevrek_model::settings::WorkspaceProfile| {
                profile.label().eq_ignore_ascii_case(new.trim())
                    || profile.name.trim().eq_ignore_ascii_case(new.trim())
            };
            if changed.desktop.workspaces_on(place).iter().any(shown) {
                return taken();
            }
            if changed.desktop.keep_workspace_on(place, name, new) {
                Renaming::Apply(Box::new(changed))
            } else {
                Renaming::Refused("This workspace could not be written down.".to_string())
            }
        }
    }
}

/// How large the box is that asks for a workspace's new name.
pub const RENAME_SIZE: (u32, u32) = (340, 132);

/// The box that asks for a workspace's new name. `Some(true)`: Enter was
/// pressed on a name; `Some(false)`: it is to be put away.
pub fn rename_box(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    old: &str,
    name: &mut String,
    problem: &str,
) -> Option<bool> {
    let mut answer = None;
    egui::Frame::new()
        .fill(palette.surface)
        .corner_radius(12)
        .inner_margin(16)
        .show(ui, |ui| {
            ui.label(
                egui::RichText::new(format!("Rename workspace \u{201c}{old}\u{201d}"))
                    .size(14.0)
                    .color(palette.text),
            );
            ui.add_space(8.0);
            let field = ui.add(
                egui::TextEdit::singleline(name)
                    .desired_width(f32::INFINITY)
                    .hint_text("Its new name"),
            );
            if !field.has_focus() && !field.lost_focus() {
                field.request_focus();
            }
            if field.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter)) {
                answer = Some(!name.trim().is_empty());
            }
            ui.add_space(6.0);
            let words = if problem.is_empty() {
                "Enter keeps it, Escape leaves it as it is."
            } else {
                problem
            };
            ui.label(egui::RichText::new(words).size(12.0).color(palette.muted));
        });
    answer
}

/// What the panel of this display of the state shows.
pub fn view_of(monitor: &Value) -> View {
    view_at(monitor, None)
}

/// A display of the state, as a configuration can name it: by the names
/// the window manager knows it by, its place among the displays, and
/// whether it is the primary one.
pub fn place_of(monitor: &Value, index: Option<usize>) -> gevrek_model::settings::DisplayRef {
    gevrek_model::settings::DisplayRef::of_state(monitor, index)
}

/// What the panel of this display of the state shows; `index` is the
/// display's place among the state's displays.
pub fn view_at(monitor: &Value, index: Option<usize>) -> View {
    let shown_id = &monitor["workspace"]["id"];
    let mut found = View {
        focused: monitor["is_focused"].as_bool().unwrap_or(false),
        place: place_of(monitor, index),
        ..Default::default()
    };
    let workspaces = monitor["workspaces"].as_array().into_iter().flatten();
    for (index, workspace) in workspaces.enumerate() {
        let shown = &workspace["id"] == shown_id;
        let listed = workspace["detailed_windows"].as_array().map_or(0, Vec::len);
        // Where only the number is told (a workspace that is not shown).
        let counted = workspace["total_windows"].as_u64().unwrap_or(0) as usize;
        let name = workspace["name"].as_str().unwrap_or("?").to_string();
        // (What is shown of it: its title. A window manager that tells
        // none tells the name.)
        let title = workspace["title"]
            .as_str()
            .map(str::trim)
            .filter(|title| !title.is_empty())
            .unwrap_or(&name);
        let tasks = tasks_of(workspace, shown);
        found.tabs.push(Tab {
            label: tab_label(title, index),
            configured: workspace["configured"].as_bool().unwrap_or(false),
            name,
            shown,
            windows: listed.max(counted),
            urgent: tasks.iter().any(|task| task.urgent),
        });
        found.all_tasks.extend(tasks);
        if shown {
            found.layout = workspace["layout_type"].as_str().unwrap_or("").to_string();
            found.floating = workspace["tiling_enabled"].as_bool() == Some(false);
            let focused_of = |list: &Value| {
                list.as_array()
                    .into_iter()
                    .flatten()
                    .find(|window| window["is_focused"].as_bool().unwrap_or(false))
                    .and_then(|window| window["title"].as_str())
                    .map(str::to_string)
            };
            found.map = crate::canvas_map::of(workspace);
            found.tasks = tasks_of(workspace, true);
            found.title = focused_of(&workspace["detailed_windows"])
                .or_else(|| focused_of(&workspace["windows"]))
                .unwrap_or_default();
        }
    }
    found
}

/// What the window manager has to tell, from its state.
pub fn notices(state: &Value) -> Vec<Notice> {
    state["notices"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|notice| Notice {
            id: notice["id"]
                .as_str()
                .filter(|id| !id.is_empty())
                .or(notice["title"].as_str())
                .unwrap_or("")
                .to_string(),
            title: notice["title"].as_str().unwrap_or("").to_string(),
            text: notice["text"].as_str().unwrap_or("").to_string(),
        })
        .collect()
}

/// The accent the desktop has now where it is not the configuration's
/// own (the wallpaper's colour), by the window manager's state.
pub fn accent(state: &Value) -> Option<(u8, u8, u8)> {
    let colour = u32::try_from(state["accent_rgb"].as_u64()?).ok()?;
    Some(((colour >> 16) as u8, (colour >> 8) as u8, colour as u8))
}

/// The notices that were not there the last time: each is told once when
/// it arises, however often the state is asked for while it holds. One
/// that went and comes back has arisen again. `told` is what was there
/// the last time, and is brought up to now.
pub fn arisen(notices: &[Notice], told: &mut std::collections::HashSet<String>) -> Vec<Notice> {
    let new = notices
        .iter()
        .filter(|notice| !told.contains(&notice.id))
        .cloned()
        .collect();
    *told = notices.iter().map(|notice| notice.id.clone()).collect();
    new
}

/// The set of keys that is in use, when it is not the usual one.
pub fn mode(state: &Value) -> &str {
    match state["active_binding_submap"].as_str() {
        Some(mode) if !mode.is_empty() && mode != "default" => mode,
        _ => "",
    }
}

/// A rectangle of the desktop, in the pixels of the screen: x, y, width,
/// height.
pub type Rect = (i32, i32, i32, i32);

/// What stands between a display's name and a panel's id in the key of
/// a panel on a display (a sign no name has).
const KEY_BETWEEN: char = '\u{1f}';

/// What one panel on one display is known by among the open panels: the
/// display and the panel's id. (For a panel whose id is not told, the
/// display alone: a window manager from before there were several.)
pub fn key(display: &str, panel: &str) -> String {
    if panel.is_empty() {
        display.to_string()
    } else {
        format!("{display}{KEY_BETWEEN}{panel}")
    }
}

/// Which list of pins a panel shows on a display: its own (`pins`), or
/// where each display has pins of its own, that display's (nothing: no
/// pins on it).
pub fn pins_list(bar: &PanelProfile, display: &str) -> String {
    if bar.pins.trim().is_empty() {
        String::new()
    } else if bar.pins_per_display && !display.is_empty() {
        gevrek_model::command::display_pins(bar.pins.trim(), display)
    } else {
        bar.pins.trim().to_string()
    }
}

/// The display of a panel's key.
pub fn key_display(key: &str) -> &str {
    key.split(KEY_BETWEEN).next().unwrap_or(key)
}

/// The panel's id of a panel's key (nothing: the first there is).
pub fn key_panel(key: &str) -> &str {
    key.split_once(KEY_BETWEEN).map_or("", |(_, panel)| panel)
}

/// The rectangle a state gives by where it is and how large, where it
/// gives one that is a rectangle.
pub fn rect_of(at: &Value, size: &Value) -> Option<Rect> {
    let whole = |value: &Value| value.as_f64().map(|number| number.round() as i32);
    let rect = (
        whole(&at["x"])?,
        whole(&at["y"])?,
        whole(&size["width"])?,
        whole(&size["height"])?,
    );
    (rect.2 > 0 && rect.3 > 0).then_some(rect)
}

/// Where the panels of one display of the state belong: each one's id
/// (nothing where the state tells of one panel without saying which) and
/// its rectangle.
fn panels_of(monitor: &Value) -> Vec<(String, Rect)> {
    let told: Vec<(String, Rect)> = monitor["panels"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|panel| {
            Some((
                panel["id"].as_str().unwrap_or_default().to_string(),
                rect_of(&panel["position"], &panel["size"])?,
            ))
        })
        .collect();
    if !told.is_empty() {
        return told;
    }
    rect_of(&monitor["bar_position"], &monitor["bar_size"])
        .map(|rect| (String::new(), rect))
        .into_iter()
        .collect()
}

/// Where the window manager keeps room for the panels: the key of each
/// panel on each display ([`key`]) and its rectangle. A display the
/// window manager keeps no room on (no panel in its configuration) has
/// none among them.
///
/// This is how the window manager's names for the displays (the model's
/// name, `Monitor ACM2702 (2)`) and the system's (`DISPLAY1`) meet on
/// Windows: by the place. The panel of a display is put at the rectangle
/// the window manager gives for it, and is so on the display it means,
/// whatever either calls it.
pub fn places(state: &Value) -> Vec<(String, Rect)> {
    displays(state)
        .into_iter()
        .flat_map(|(name, monitor)| {
            panels_of(monitor)
                .into_iter()
                .map(move |(panel, rect)| (key(&name, &panel), rect))
        })
        .collect()
}

/// What the shell knows of a display to put a surface on it by itself:
/// the room windows have there, the panel's rectangle where there is one
/// (both in the pixels of the screen), and the pixels to a logical pixel.
#[derive(Debug, Clone, PartialEq)]
pub struct Room {
    pub work: Rect,
    /// The panels of the display, each where it is.
    pub bars: Vec<Rect>,
    pub scale: f32,
    /// The display has the keyboard's window.
    pub focused: bool,
    /// The window manager's name for the display (`name_of`): what a
    /// command names it by (`expect_window`).
    pub name: String,
}

/// The rooms of the displays of the window manager's state. A display
/// the state gives no size for is not among them.
pub fn rooms(state: &Value) -> Vec<Room> {
    let rect = rect_of;
    state["monitors"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|monitor| {
            // The room for windows where it is told, else all of the display.
            let work = rect(&monitor["work_position"], &monitor["work_size"])
                .or_else(|| rect(&monitor["position"], &monitor["size"]))?;
            Some(Room {
                work,
                bars: panels_of(monitor).into_iter().map(|(_, at)| at).collect(),
                scale: monitor["scale"]
                    .as_f64()
                    .filter(|scale| scale.is_finite() && *scale >= 0.5)
                    .unwrap_or(1.0) as f32,
                focused: monitor["is_focused"].as_bool().unwrap_or(false),
                name: name_of(monitor).unwrap_or_default().to_string(),
            })
        })
        .collect()
}

/// The display a surface the person asked for opens on.
///
/// What is pressed on a panel (its button, a line of its menu, what a
/// press on it was set to do) opens on that panel's display, whichever
/// display has the keyboard; what a key or a command asks for, on the one
/// with the keyboard. Never where the pointer happens to be, nor on the
/// display with the keyboard for a press on another display's panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum On {
    /// The display of the panel the window manager keeps this rectangle
    /// for.
    Panel(Rect),
    /// The display with the keyboard's window.
    Keyboard,
}

/// The room of the display a surface asked for `on` there opens in: for
/// a panel, the display that keeps room for it (else the one its middle
/// is on, else the one nearest to it); for the keyboard, the display with
/// it (else the first). `None` while the window manager has told of no
/// displays.
pub fn room_on(rooms: &[Room], on: On) -> Option<&Room> {
    match on {
        On::Keyboard => rooms.iter().find(|room| room.focused).or(rooms.first()),
        On::Panel(at) => rooms
            .iter()
            .find(|room| room.bars.contains(&at))
            .or_else(|| {
                // (Its middle, and how far that is from each room.)
                let (x, y) = (at.0 + at.2 / 2, at.1 + at.3 / 2);
                let away = |(left, top, width, height): Rect| {
                    let across = (left - x).max(x - (left + width)).max(0) as i64;
                    let down = (top - y).max(y - (top + height)).max(0) as i64;
                    across * across + down * down
                };
                rooms.iter().min_by_key(|room| away(room.work))
            }),
    }
}

/// The rectangle of a surface in the top right corner of a display's
/// room, `gap` from its edges, and under the panel where that is at the
/// top (the window manager keeps the panel's room, so nothing else knows
/// to keep clear of it). Never larger than the room that is left.
pub fn corner(room: &Room, size: (i32, i32), gap: i32) -> Rect {
    corner_at(
        room,
        size,
        gap,
        gevrek_model::settings::NotificationCorner::TopRight,
    )
}

/// The same in any corner of the room: under a panel at the top, over one
/// at the bottom.
pub fn corner_at(
    room: &Room,
    size: (i32, i32),
    gap: i32,
    corner: gevrek_model::settings::NotificationCorner,
) -> Rect {
    use gevrek_model::settings::NotificationCorner as Corner;
    let (x, y, width, height) = room.work;
    let (mut top, mut bottom) = (y, y + height);
    let (mut from, mut to) = (x, x + width);
    for (bar_x, bar_y, bar_width, bar_height) in room.bars.iter().copied() {
        if bar_width >= bar_height {
            // A panel in the upper half is at the top, else at the bottom.
            if bar_y + bar_height / 2 < y + height / 2 {
                top = top.max(bar_y + bar_height);
            } else {
                bottom = bottom.min(bar_y);
            }
        } else if bar_x + bar_width / 2 < x + width / 2 {
            // One down a side: at the left, or at the right. (It was
            // taken for one at the top, and nothing had room under it.)
            from = from.max(bar_x + bar_width);
        } else {
            to = to.min(bar_x);
        }
    }
    let wide = size.0.min(to - from - 2 * gap).max(1);
    let high = size.1.min(bottom - top - 2 * gap).max(1);
    let left = match corner {
        Corner::TopLeft | Corner::BottomLeft => from + gap,
        Corner::TopRight | Corner::BottomRight => to - gap - wide,
    };
    let up = match corner {
        Corner::TopLeft | Corner::TopRight => top + gap,
        Corner::BottomLeft | Corner::BottomRight => bottom - gap - high,
    };
    (left, up, wide, high)
}

/// The displays of the window manager's state, each with a name no other
/// has: its own (see [`name_of`]), or its number where it has none or
/// another display came with the same. Two displays are never one panel.
pub fn displays(state: &Value) -> Vec<(String, &Value)> {
    let mut found: Vec<(String, &Value)> = Vec::new();
    for (index, monitor) in state["monitors"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
    {
        let name = match name_of(monitor) {
            None => format!("#{index}"),
            Some(name) if found.iter().any(|(known, _)| known == name) => {
                format!("{name} #{index}")
            }
            Some(name) => name.to_string(),
        };
        found.push((name, monitor));
    }
    found
}

/// What has to happen to the panels that are open so that they are the
/// ones wanted.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Plan {
    /// Panels of displays that are gone, or that have none any more.
    pub close: Vec<String>,
    pub open: Vec<(String, Rect)>,
    /// Panels that stay, at another rectangle.
    pub put: Vec<(String, Rect)>,
}

/// Compare the panels that are open with the ones wanted, by display.
pub fn plan(open: &[(String, Rect)], wanted: &[(String, Rect)]) -> Plan {
    let mut plan = Plan::default();
    for (name, _) in open {
        if !wanted.iter().any(|(wanted, _)| wanted == name) {
            plan.close.push(name.clone());
        }
    }
    for (name, rect) in wanted {
        match open.iter().find(|(known, _)| known == name) {
            None => plan.open.push((name.clone(), *rect)),
            Some((_, now)) if now != rect => plan.put.push((name.clone(), *rect)),
            Some(_) => {}
        }
    }
    plan
}

/// Whether an event of the window manager can change what a panel shows:
/// then its state is asked for. Windows that are only moved or resized,
/// gestures on their way and keys that were pressed change nothing a
/// panel shows, and there are many of them.
pub fn follows(kind: &str) -> bool {
    kind.starts_with("workspace.")
        || kind.starts_with("layout.")
        || kind.starts_with("output.")
        || kind.starts_with("keyboard.")
        || kind.starts_with("notices.")
        // (A program that waits has its window ask for attention.)
        || kind.starts_with("status.")
        || matches!(
            kind,
            "window.created"
                | "window.destroyed"
                | "window.focused"
                | "window.minimized"
                | "window.restored"
                | "window.metadata_changed"
                | "window.attention"
                | "window.unmapped"
                // A window that was let go of may be on another display
                // now, or at another place among its workspace's: once
                // for a drag, not many times a second as while it moves.
                // (Left out, the panel of the display a window was
                // dragged from listed it until something else happened.)
                | "window.drag_ended"
                // And however else a window came to another workspace or
                // display: the window manager tells it from what it
                // publishes.
                | "window.workspace_changed"
                // A command may have moved a window to another workspace,
                // or changed the keys' mode: neither has an event.
                | "dispatch.succeeded"
                | "configuration.reloaded"
                | "runtime.started"
        )
}

/// The windows the window manager's state lists, by the ids it gave them.
pub fn windows(state: &Value) -> std::collections::HashSet<u64> {
    let mut found = std::collections::HashSet::new();
    for monitor in state["monitors"].as_array().into_iter().flatten() {
        for workspace in monitor["workspaces"].as_array().into_iter().flatten() {
            for list in [&workspace["windows"], &workspace["detailed_windows"]] {
                for window in list.as_array().into_iter().flatten() {
                    if let Some(id) = window["window_id"].as_u64() {
                        found.insert(id);
                    }
                }
            }
        }
    }
    found
}

/// Whether an event is a reason to ask for the state: it is of a kind
/// that can change what a panel shows ([`follows`]), and where it tells
/// that a window went or changed, the window is one the state had.
///
/// On Windows the window manager tells of every window of the desktop
/// that closes, the ones it never had among them (a tooltip, a menu):
/// several a second on a desktop nobody touches. A panel has nothing of
/// those to forget.
pub fn concerns(kind: &str, window: Option<u64>, known: &std::collections::HashSet<u64>) -> bool {
    follows(kind)
        && match kind {
            "window.destroyed"
            | "window.minimized"
            | "window.unmapped"
            | "window.metadata_changed" => window.is_none_or(|id| known.contains(&id)),
            _ => true,
        }
}

/// Whether this system's shell can do what a module is for. One that
/// cannot is not drawn: a button that does nothing would be a lie.
///
/// Every module this version knows has what it opens on both systems
/// (on Windows the bell is for gevrek's own notifications: the system
/// keeps its own in its own centre); one it does not know is left out.
pub fn works_here(module: &PanelModule) -> bool {
    // (A copy works where what it is a copy of does.)
    let kind = module.kind();
    // The keyboard's layout is the window manager's to tell and to change
    // on Linux alone: on Windows the system has its own sign for it. (It
    // counted as working there, drew nothing, and was not among what the
    // shell says it leaves out.)
    if cfg!(windows) && matches!(kind, PanelModule::Keyboard) {
        return false;
    }
    // (Neither the remote desktop nor its windows are on macOS.)
    if cfg!(target_os = "macos") && matches!(kind, PanelModule::RemoteWindows) {
        return false;
    }
    !matches!(kind, PanelModule::Other(_))
}

/// The modules of a panel that are left out on this system, each once,
/// in the order they stand: to say so where the user can read it.
pub fn left_out(bars: &[PanelProfile]) -> Vec<PanelModule> {
    let mut found: Vec<PanelModule> = Vec::new();
    for bar in bars.iter().filter(|bar| bar.enabled) {
        for module in bar.left.iter().chain(&bar.centre).chain(&bar.right) {
            if !works_here(module) && !found.contains(module) {
                found.push(module.clone());
            }
        }
    }
    found
}

/// How far a wheel's event turns it, in notches: away from the user is
/// more than nothing. A touchpad sends points, forty to a notch.
pub fn notches(unit: egui::MouseWheelUnit, turned: f32) -> f32 {
    match unit {
        egui::MouseWheelUnit::Point => turned / 40.0,
        egui::MouseWheelUnit::Line | egui::MouseWheelUnit::Page => turned,
    }
}

/// Take the whole notches out of what a wheel has turned so far (parts of
/// one are kept for the next time): the workspaces to go on by, where
/// turning towards the user goes to the next one.
pub fn steps(turned: &mut f32) -> i32 {
    let whole = turned.trunc();
    *turned -= whole;
    -(whole as i32)
}

/// The workspace that is `steps` after the one shown (before it, when
/// negative), by its place among the tabs; round the end, as the window
/// manager's own next and previous go. `None` when that is the one shown.
pub fn wheel_to(view: &View, steps: i32) -> Option<usize> {
    let count = view.tabs.len() as i32;
    let now = view.tabs.iter().position(|tab| tab.shown)? as i32;
    let then = (now + steps).rem_euclid(count);
    (then != now).then_some(then as usize)
}

/// How long the wheel counts on from the workspace it last asked for
/// while the window manager has not yet told that it is shown.
const HEADING_HOLDS: std::time::Duration = std::time::Duration::from_millis(600);

/// What the wheel has done over one panel.
#[derive(Debug, Default)]
pub struct Wheel {
    /// Turned and not yet counted: the part of a notch.
    turned: f32,
    /// The workspace last asked for, by its place, and when. The panel
    /// hears of the switch a moment later; a wheel turned fast counts on
    /// from here, not from the workspace the panel was last told of.
    heading: Option<(usize, std::time::Instant)>,
}

impl Wheel {
    /// The wheel was turned by `turned` notches: the whole notches it came
    /// to (towards the user: more), the rest kept for the next turn.
    pub fn steps(&mut self, turned: f32) -> i32 {
        self.turned += turned;
        steps(&mut self.turned)
    }

    /// The wheel was turned by `turned` notches at `now`: the workspace to
    /// ask for, by its place among the tabs, if any.
    pub fn turn(&mut self, view: &View, turned: f32, now: std::time::Instant) -> Option<usize> {
        self.turned += turned;
        let steps = steps(&mut self.turned);
        let count = view.tabs.len() as i32;
        let shown = view.tabs.iter().position(|tab| tab.shown)?;
        let from = match self.heading {
            Some((index, since))
                if index < view.tabs.len()
                    && now.saturating_duration_since(since) < HEADING_HOLDS =>
            {
                index
            }
            _ => shown,
        };
        if steps == 0 {
            return None;
        }
        let then = (from as i32 + steps).rem_euclid(count) as usize;
        if then == from {
            return None;
        }
        self.heading = Some((then, now));
        Some(then)
    }
}

/// How much deeper than the panel its surface is, on its side away from
/// its edge, in points: room for its shadow (none without one).
pub fn overhang(bar: &PanelProfile, shadow: Option<&gevrek_model::settings::ShellShadow>) -> u32 {
    // (Not on macOS: a surface there lets the pointer through all of
    // itself or none, and the room of a shadow would take the presses
    // meant for the windows beside the panel.)
    if cfg!(target_os = "macos") {
        return 0;
    }
    let cast = match shadow {
        Some(shadow) if bar.shadow && bar.style != PanelStyle::Bare && shadow.strength > 0 => {
            shadow.reach()
        }
        _ => 0,
    };
    // (A panel from side to side curves towards the windows at its ends.)
    let flare = if reaches_across(bar) {
        flare_of(bar)
    } else {
        0
    };
    cast.max(flare)
}

/// How far a panel's corners curve outward where it meets the display's
/// edge (`flare`): only a strip with no room between it and the edge.
fn flare_of(bar: &PanelProfile) -> u32 {
    if bar.style != PanelStyle::Bar || margin_of(bar) != 0 {
        return 0;
    }
    bar.flare.min(64)
}

/// The panel reaches from one side of the display to the other.
fn reaches_across(bar: &PanelProfile) -> bool {
    bar.fit == PanelFit::Full && bar.width == 0
}

/// The room between a panel and the display's edges. (One that is out of
/// sight at times stands at the display's very edge: the pointer comes
/// there to bring it back.)
fn margin_of(bar: &PanelProfile) -> u32 {
    if bar.hide == gevrek_model::settings::PanelHide::Never {
        bar.margin.min(100)
    } else {
        0
    }
}

/// Each corner's radius (`corners`, else `corner_radius`), square where
/// an outward curve joins it (top left, top right, bottom right, bottom
/// left).
pub fn corners_of(bar: &PanelProfile, squared: [bool; 4]) -> egui::CornerRadius {
    let all = bar.corners.unwrap_or([bar.corner_radius; 4]);
    let at = |index: usize| {
        if squared[index] {
            0
        } else {
            all[index].min(100) as u8
        }
    };
    egui::CornerRadius {
        nw: at(0),
        ne: at(1),
        se: at(2),
        sw: at(3),
    }
}

/// One outward curve of a panel: the corner of the strip it starts at,
/// and the centre of the circle it is cut by (a square between them is
/// filled, all but the circle's quarter).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Flare {
    pub at: egui::Pos2,
    pub centre: egui::Pos2,
}

impl Flare {
    /// The square it fills.
    pub fn square(&self) -> egui::Rect {
        egui::Rect::from_two_pos(self.at, self.centre)
    }

    /// Its curve, from the strip's side to the display's edge.
    fn curve(&self) -> Vec<egui::Pos2> {
        let radius = (self.centre.x - self.at.x).abs();
        let first = (self.at.y - self.centre.y).signum();
        let second = (self.at.x - self.centre.x).signum();
        let from = f32::atan2(first, 0.0);
        let to = f32::atan2(0.0, second);
        let mut turn = to - from;
        if turn > std::f32::consts::PI {
            turn -= std::f32::consts::TAU;
        } else if turn < -std::f32::consts::PI {
            turn += std::f32::consts::TAU;
        }
        let steps = ((radius / 2.0).ceil() as usize).clamp(4, 24);
        (0..=steps)
            .map(|step| {
                let angle = from + turn * step as f32 / steps as f32;
                self.centre + radius * egui::vec2(angle.cos(), angle.sin())
            })
            .collect()
    }

    /// What is drawn of it: filled in the panel's colour, the curve in
    /// its line where it has one.
    pub fn shapes(&self, fill: egui::Color32, line: Option<egui::Stroke>) -> Vec<egui::Shape> {
        let curve = self.curve();
        let mut mesh = egui::Mesh::default();
        mesh.colored_vertex(self.at, fill);
        for point in &curve {
            mesh.colored_vertex(*point, fill);
        }
        for index in 1..curve.len() as u32 {
            mesh.add_triangle(0, index, index + 1);
        }
        let mut shapes = vec![egui::Shape::mesh(mesh)];
        match line {
            Some(line) => shapes.push(egui::Shape::line(curve, line)),
            // (Its edge smooth: a mesh is drawn without it.)
            None if fill.a() == 255 => {
                shapes.push(egui::Shape::line(curve, egui::Stroke::new(1.0, fill)));
            }
            None => {}
        }
        shapes
    }
}

/// Where a strip's corners curve outward (`flare`), and which of its
/// corners they join, square (top left, top right, bottom right, bottom
/// left). From side to side, it curves towards the windows at both its
/// ends, in `room` (the surface, deeper by its overhang); narrower than
/// the display, it curves into the display beside it, in `whole`.
pub fn flares(
    bar: &PanelProfile,
    strip: egui::Rect,
    whole: egui::Rect,
    room: egui::Rect,
) -> (Vec<Flare>, [bool; 4]) {
    let radius = flare_of(bar) as f32;
    let mut squared = [false; 4];
    if radius < 1.0 {
        return (Vec::new(), squared);
    }
    let (left, top, right, bottom) = (strip.left(), strip.top(), strip.right(), strip.bottom());
    let across = if bar.edge.is_upright() {
        top <= whole.top() + 0.5 && bottom >= whole.bottom() - 0.5
    } else {
        left <= whole.left() + 0.5 && right >= whole.right() - 0.5
    };
    // Each: the strip's corner, which way it goes (across, down) and the
    // corner of the strip it joins.
    type Piece = ((f32, f32), (f32, f32), usize);
    let pieces: [Piece; 2] = match (bar.edge, across) {
        (PanelEdge::Top, true) => [
            ((left, bottom), (1.0, 1.0), 3),
            ((right, bottom), (-1.0, 1.0), 2),
        ],
        (PanelEdge::Top, false) => [((left, top), (-1.0, 1.0), 0), ((right, top), (1.0, 1.0), 1)],
        (PanelEdge::Bottom, true) => [
            ((left, top), (1.0, -1.0), 0),
            ((right, top), (-1.0, -1.0), 1),
        ],
        (PanelEdge::Bottom, false) => [
            ((left, bottom), (-1.0, -1.0), 3),
            ((right, bottom), (1.0, -1.0), 2),
        ],
        (PanelEdge::Left, true) => [
            ((right, top), (1.0, 1.0), 1),
            ((right, bottom), (1.0, -1.0), 2),
        ],
        (PanelEdge::Left, false) => [
            ((left, top), (1.0, -1.0), 0),
            ((left, bottom), (1.0, 1.0), 3),
        ],
        (PanelEdge::Right, true) => [
            ((left, top), (-1.0, 1.0), 0),
            ((left, bottom), (-1.0, -1.0), 3),
        ],
        (PanelEdge::Right, false) => [
            ((right, top), (-1.0, -1.0), 1),
            ((right, bottom), (-1.0, 1.0), 2),
        ],
    };
    // (Beside the strip it is no deeper than the strip; it is drawn only
    // where there is room for all of it.)
    let thick = if bar.edge.is_upright() {
        strip.width()
    } else {
        strip.height()
    };
    let radius = if across { radius } else { radius.min(thick) };
    let within = if across { room } else { whole };
    let mut made = Vec::new();
    for ((x, y), (dx, dy), corner) in pieces {
        let flare = Flare {
            at: egui::pos2(x, y),
            centre: egui::pos2(x + dx * radius, y + dy * radius),
        };
        if within.expand(0.5).contains_rect(flare.square()) {
            made.push(flare);
            squared[corner] = true;
        }
    }
    (made, squared)
}

/// The shadow a panel's piece casts, as egui paints it.
fn shadow_of(
    bar: &PanelProfile,
    shadow: Option<&gevrek_model::settings::ShellShadow>,
) -> Option<egui::epaint::Shadow> {
    let shadow = shadow.filter(|_| overhang(bar, shadow) > 0)?;
    let (x, y) = shadow.offset();
    // (As dark as it is asked, times how solid the panel is.)
    let alpha = (u32::from(shadow.strength) * u32::from(bar.opacity) / 255) as u8;
    Some(egui::epaint::Shadow {
        offset: [x.round() as i8, y.round() as i8],
        blur: shadow.size.min(48) as u8,
        spread: 0,
        color: egui::Color32::from_black_alpha(alpha),
    })
}

/// The line around a panel's piece, where it has one.
fn outline_of(bar: &PanelProfile, text: egui::Color32) -> Option<egui::Stroke> {
    (bar.outline > 0).then(|| {
        let colour = match bar.outline_colour {
            Some((red, green, blue)) => egui::Color32::from_rgb(red, green, blue),
            None => text.gamma_multiply(0.22),
        };
        egui::Stroke::new(f32::from(bar.outline.min(16)), colour)
    })
}

/// What decides where a panel's surface is: when it changes, the surface
/// is made anew. (Its overhang is the last.)
pub fn geometry(
    bar: &PanelProfile,
    shadow: Option<&gevrek_model::settings::ShellShadow>,
) -> (PanelEdge, u32, u32, bool, u32) {
    (
        bar.edge,
        bar.height.clamp(16, 200),
        // (One that is out of sight at times stands at the display's
        // very edge: the pointer comes there to bring it back.)
        margin_of(bar),
        // Over the windows: no room is kept for it.
        !bar.keeps_room(),
        overhang(bar, shadow),
    )
}

/// How long a panel that is to be out of sight stays after the pointer
/// left it (or the window that covers it came).
pub const HIDE_AFTER: std::time::Duration = std::time::Duration::from_millis(700);

/// How much of a panel that is out of sight is left at the display's
/// edge for the pointer to come to, in points.
pub const HIDDEN_STRIP: f32 = 3.0;

/// How long a panel takes to slide out of sight, or back.
pub const SLIDE: std::time::Duration = std::time::Duration::from_millis(160);

/// While a panel slides it is drawn again at once: the display sets the
/// pace, as each frame waits until the one before is shown.
const SLIDE_FRAME: std::time::Duration = std::time::Duration::ZERO;

/// Whether a panel that is out of sight at times is in sight now.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Hiding {
    /// Since when nothing has held it in sight.
    away_since: Option<std::time::Instant>,
    /// It is out of sight.
    pub hidden: bool,
    /// It slides: since when, and whether out of sight (else back).
    sliding: Option<(std::time::Instant, bool)>,
    /// How fast it slides, in percent (`animations.speed`; none: 100).
    pub speed: Option<u32>,
    /// It is raised over everything, full-screen windows too (while a
    /// menu of a panel or the control centre is open).
    pub raised: bool,
}

impl Hiding {
    /// How long it takes to slide, at its speed.
    fn slide_length(&self) -> std::time::Duration {
        SLIDE.mul_f32(100.0 / self.speed.unwrap_or(100).clamp(25, 400) as f32)
    }

    /// One look: whether the panel is in sight (also while it slides),
    /// and when to look again where that depends on the clock.
    /// `in_the_way`: what it hides for is there ([`in_the_way`]). `held`: the pointer is over it, or
    /// a menu of its is open. `still`: nothing is to move (the person
    /// asked for less motion): it is there or not.
    pub fn step(
        &mut self,
        hide: gevrek_model::settings::PanelHide,
        in_the_way: bool,
        held: bool,
        still: bool,
        now: std::time::Instant,
    ) -> (bool, Option<std::time::Duration>) {
        use gevrek_model::settings::PanelHide;
        let to_hide = match hide {
            PanelHide::Never => false,
            PanelHide::Always => true,
            PanelHide::Covered | PanelHide::Occupied => in_the_way,
        };
        if !to_hide || held {
            self.away_since = None;
            // Back from out of sight, or turned round on its way out:
            // from where it is.
            let out = self.slide(now);
            let was_hidden = std::mem::replace(&mut self.hidden, false);
            match self.sliding {
                _ if still || hide == PanelHide::Never && !was_hidden && out == 0.0 => {
                    self.sliding = None;
                }
                Some((_, false)) => {}
                _ if out > 0.0 => {
                    self.sliding = Some((now - self.slide_length().mul_f32(1.0 - out), false));
                }
                _ => self.sliding = None,
            }
            if let Some((since, false)) = self.sliding {
                if now.saturating_duration_since(since) >= self.slide_length() {
                    self.sliding = None;
                }
            }
            return (true, self.sliding.map(|_| SLIDE_FRAME));
        }
        if self.hidden {
            return (false, None);
        }
        // On its way out: until it is.
        if let Some((since, true)) = self.sliding {
            if now.saturating_duration_since(since) >= self.slide_length() {
                self.sliding = None;
                self.hidden = true;
                return (false, None);
            }
            return (true, Some(SLIDE_FRAME));
        }
        let since = *self.away_since.get_or_insert(now);
        let gone = now.saturating_duration_since(since);
        if gone < HIDE_AFTER {
            return (true, Some(HIDE_AFTER - gone));
        }
        if still {
            self.sliding = None;
            self.hidden = true;
            return (false, None);
        }
        // (From where it is, where it was on its way back.)
        let out = self.slide(now);
        self.sliding = Some((now - self.slide_length().mul_f32(out), true));
        (true, Some(SLIDE_FRAME))
    }

    /// How far out of sight the panel is now: 0 in its place, 1 all the
    /// way out, and between the two while it slides.
    pub fn slide(&self, now: std::time::Instant) -> f32 {
        match self.sliding {
            Some((since, out)) => {
                let gone = (now.saturating_duration_since(since).as_secs_f32()
                    / self.slide_length().as_secs_f32())
                .clamp(0.0, 1.0);
                if out {
                    gone
                } else {
                    1.0 - gone
                }
            }
            None if self.hidden => 1.0,
            None => 0.0,
        }
    }
}

/// A slide as it is seen: slow at its ends.
pub fn eased(slide: f32) -> f32 {
    let slide = slide.clamp(0.0, 1.0);
    slide * slide * (3.0 - 2.0 * slide)
}

/// The part of a hidden panel's surface that stays for the pointer to
/// come to: a strip at the surface's outer edge (the display's).
pub fn hidden_reach(whole: egui::Rect, edge: PanelEdge) -> egui::Rect {
    match edge {
        PanelEdge::Top => egui::Rect::from_min_max(
            whole.min,
            egui::pos2(whole.right(), whole.top() + HIDDEN_STRIP),
        ),
        PanelEdge::Bottom => egui::Rect::from_min_max(
            egui::pos2(whole.left(), whole.bottom() - HIDDEN_STRIP),
            whole.max,
        ),
        PanelEdge::Left => egui::Rect::from_min_max(
            whole.min,
            egui::pos2(whole.left() + HIDDEN_STRIP, whole.bottom()),
        ),
        PanelEdge::Right => egui::Rect::from_min_max(
            egui::pos2(whole.right() - HIDDEN_STRIP, whole.top()),
            whole.max,
        ),
    }
}

/// The same for a panel that is a window placed at `at` (the pixels of
/// the screen): the strip of the screen its window is while it is out of
/// sight, `strip` pixels thick at the panel's outer edge.
pub fn hidden_place(at: Rect, edge: PanelEdge, strip: i32) -> Rect {
    let (x, y, width, height) = at;
    let strip = strip.max(1);
    match edge {
        PanelEdge::Top => (x, y, width, strip.min(height)),
        PanelEdge::Bottom => (x, y + (height - strip).max(0), width, strip.min(height)),
        PanelEdge::Left => (x, y, strip.min(width), height),
        PanelEdge::Right => (x + (width - strip).max(0), y, strip.min(width), height),
    }
}

/// Whether what a panel hides for is there: a window where it stands
/// (`covered`), or any on the workspace (`occupied`).
pub fn in_the_way(
    state: &Value,
    display: &str,
    at: Rect,
    hide: gevrek_model::settings::PanelHide,
) -> bool {
    use gevrek_model::settings::PanelHide;
    let everywhere = (i32::MIN / 4, i32::MIN / 4, i32::MAX / 2, i32::MAX / 2);
    match hide {
        PanelHide::Never | PanelHide::Always => false,
        PanelHide::Covered => covered(state, display, at),
        PanelHide::Occupied => covered(state, display, everywhere),
    }
}

/// Whether a window lies where a panel stands: one of the workspace its
/// display shows, that is there to be seen, over the rectangle `at` (the
/// pixels of the screen).
pub fn covered(state: &Value, display: &str, at: Rect) -> bool {
    let Some(monitor) = displays(state)
        .into_iter()
        .find(|(name, _)| name == display)
        .map(|(_, monitor)| monitor)
        .or_else(|| monitor_of(state, display).map(|(_, monitor)| monitor))
    else {
        return false;
    };
    let (x, y, width, height) = at;
    monitor["workspace"]["detailed_windows"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|window| !window["is_border_window"].as_bool().unwrap_or(false))
        .filter(|window| !window["is_minimized"].as_bool().unwrap_or(false))
        .filter_map(|window| rect_of(&window["position"], &window["size"]))
        .any(|(left, top, wide, high)| {
            left < x + width && x < left + wide && top < y + height && y < top + high
        })
}

/// The parts of a panel's surface behind which the desktop is shown
/// soft: what the panel is drawn on, where the panel says so, is not
/// solid, and whoever draws it can (`can`). None otherwise.
pub fn soft_parts(
    bar: &PanelProfile,
    reach: &[egui::Rect],
    can: bool,
) -> Vec<gevrek_shellkit::look::BlurRegion> {
    if !(bar.blur && bar.opacity < 255 && can) {
        return Vec::new();
    }
    // (One radius for all: the largest of its corners.)
    let corners = corners_of(bar, [false; 4]);
    let radius = f32::from(corners.nw.max(corners.ne).max(corners.se).max(corners.sw));
    reach
        .iter()
        .map(|part| gevrek_shellkit::look::BlurRegion::new(*part, radius))
        .collect()
}

/// What a panel was asked that is carried out the same wherever the
/// panel is drawn: what is playing paused, let go on or passed over (on
/// a thread of its own: the player may take its time), the panel's own
/// program started, and a window closed (`dispatch` sends the window
/// manager a command).
pub fn carry_out(asked: &Asked, bar: &PanelProfile, mut dispatch: impl FnMut(String)) {
    if let Some(ask) = asked.media {
        tell_player(ask);
    }
    // What a program plays, muted or heard again.
    if let Some(sounds) = &asked.mute {
        toggle_mute(sounds.clone());
    }
    if let Some(name) = &asked.custom_pressed {
        crate::extras::start(&bar.custom_of(name).on_press);
        crate::live::press(&custom_key(&bar.id, name), false);
    }
    if let Some(name) = &asked.custom_second {
        crate::live::press(&custom_key(&bar.id, name), true);
    }
    if let Some(window) = asked.close_window {
        dispatch(close_window(window));
    }
    if asked.minimize {
        dispatch(serde_json::json!({"command": "minimize_active"}).to_string());
    }
}

/// Ask the player what is asked of it, on a thread of its own (it may take
/// its time).
pub fn tell_player(ask: MediaAsk) {
    let what = match ask {
        MediaAsk::PlayPause => crate::media::Ask::PlayPause,
        MediaAsk::Next => crate::media::Ask::Next,
        MediaAsk::Previous => crate::media::Ask::Previous,
    };
    let _ = std::thread::Builder::new()
        .name("gevrek-panel-media".to_string())
        .spawn(move || {
            crate::media::tell(what);
        });
}

/// What a program plays, muted or heard again (each of the sound server's
/// numbers in turn), on a thread of its own.
pub fn toggle_mute(sounds: Vec<u32>) {
    let _ = std::thread::Builder::new()
        .name("gevrek-panel-mute".to_string())
        .spawn(move || {
            for sound in sounds {
                if !gevrek_system::sound::toggle_stream_mute(sound) {
                    log::debug!("the sound server did not mute {sound}");
                }
            }
        });
}

/// Do what a line of a button's menu does in the shell: `dispatch` sends
/// the window manager a command, `start` starts a program or opens a file
/// as a pin is.
pub fn carry_out_doing(
    doing: Doing,
    mut dispatch: impl FnMut(String),
    start: impl FnOnce(crate::pins::Start),
) {
    match doing {
        Doing::Start(what) => start(what),
        Doing::Media(ask) => tell_player(ask),
        Doing::Mute(sounds) => toggle_mute(sounds),
        Doing::Close(windows) => {
            for window in windows {
                dispatch(close_window(window));
            }
        }
    }
}

/// The order of the taskbar's buttons after one of them was put down on
/// another's place: those of the panel it happened on (`shown`), in
/// their new order, and after them what the order had of other panels.
pub fn order_after(order: &[u64], shown: &[u64], moved: u64, onto: u64) -> Vec<u64> {
    let mut after = reordered(shown, moved, onto);
    after.extend(
        order
            .iter()
            .copied()
            .filter(|window| !shown.contains(window)),
    );
    after
}

/// What is wanted of the thread that looks at the panels' later modules,
/// where it is another than what the thread that runs was started for
/// (`None`: it is the same, and the thread goes on).
pub fn extras_to_watch(
    bars: &[PanelProfile],
    running: Option<&crate::extras::Watch>,
) -> Option<crate::extras::Wanted> {
    let wanted = crate::extras::Wanted::of(bars);
    let same = match running {
        Some(running) => running.wanted() == &wanted,
        None => wanted.is_nothing(),
    };
    (!same).then_some(wanted)
}

/// Nothing at all on a panel's surface: the panel is out of sight.
pub fn draw_nothing(ui: &mut egui::Ui) {
    egui::CentralPanel::default()
        .frame(egui::Frame::NONE)
        .show(ui, |_| {});
}

/// How large the surface of a hint is for its words, in points.
pub fn hint_size(ui: &egui::Ui, text: &str) -> egui::Vec2 {
    let words = ui.fonts_mut(|fonts| {
        fonts.layout(
            text.to_string(),
            egui::FontId::proportional(13.0),
            egui::Color32::WHITE,
            HINT_WIDE,
        )
    });
    // (The words, the room around them, the line around that, and a
    // point to spare so that rounding never breaks a line.)
    (words.size() + egui::vec2(24.0, 16.0)).ceil()
}

/// A hint's words go on to a new line beyond this width.
const HINT_WIDE: f32 = 420.0;

/// Draw a hint: the words on the panel's own colours, on one line (or,
/// long ones, on several under each other).
pub fn draw_hint(ui: &mut egui::Ui, bar: &PanelProfile, text: &str) {
    let (red, green, blue) = bar.background;
    let (text_red, text_green, text_blue) = bar.text;
    let ink = egui::Color32::from_rgb(text_red, text_green, text_blue);
    egui::CentralPanel::default()
        .frame(
            egui::Frame::new()
                .fill(egui::Color32::from_rgb(red, green, blue))
                .stroke(egui::Stroke::new(1.0, ink.gamma_multiply(0.25)))
                .corner_radius(8)
                .inner_margin(egui::Margin::symmetric(10, 6)),
        )
        .show(ui, |ui| {
            ui.add(
                egui::Label::new(egui::RichText::new(text).size(13.0).color(ink))
                    .wrap_mode(egui::TextWrapMode::Wrap)
                    .selectable(false),
            );
        });
}

/// The room a window's picture has in the hint of its button on the
/// taskbar, in points.
pub const TASK_PICTURE_ROOM: egui::Vec2 = egui::vec2(240.0, 150.0);

/// How large the hint of a window's button is: its words, and over them
/// room for the window's picture.
pub fn task_hint_size(ui: &egui::Ui, text: &str) -> egui::Vec2 {
    let words = hint_size(ui, text);
    egui::vec2(
        words.x.max(TASK_PICTURE_ROOM.x + 20.0),
        words.y + TASK_PICTURE_ROOM.y + 8.0,
    )
}

/// The hint of a window's button on the taskbar: the window's picture
/// (where one was taken; until then its place is empty) and its title.
pub fn draw_task_hint(
    ui: &mut egui::Ui,
    bar: &PanelProfile,
    text: &str,
    picture: Option<&egui::TextureHandle>,
) {
    let (red, green, blue) = bar.background;
    let (text_red, text_green, text_blue) = bar.text;
    let ink = egui::Color32::from_rgb(text_red, text_green, text_blue);
    egui::CentralPanel::default()
        .frame(
            egui::Frame::new()
                .fill(egui::Color32::from_rgb(red, green, blue))
                .stroke(egui::Stroke::new(1.0, ink.gamma_multiply(0.25)))
                .corner_radius(8)
                .inner_margin(egui::Margin::symmetric(10, 6)),
        )
        .show(ui, |ui| {
            let (room, _) = ui.allocate_exact_size(
                egui::vec2(ui.available_width(), TASK_PICTURE_ROOM.y),
                egui::Sense::hover(),
            );
            match picture {
                Some(picture) => {
                    // As large as its room lets it be, in its own shape.
                    let size = picture.resolution_vec2();
                    let by = (room.width() / size.x.max(1.0)).min(room.height() / size.y.max(1.0));
                    let place = egui::Rect::from_center_size(room.center(), size * by);
                    ui.painter().image(
                        picture.id(),
                        place,
                        egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                        egui::Color32::WHITE,
                    );
                }
                None => {
                    ui.painter()
                        .rect_filled(room.shrink(2.0), 6.0, ink.gamma_multiply(0.06));
                }
            }
            ui.add_space(2.0);
            ui.add(
                egui::Label::new(egui::RichText::new(text).size(13.0).color(ink))
                    .wrap_mode(egui::TextWrapMode::Wrap)
                    .selectable(false),
            );
        });
}

/// When the pointer has rested on something this long, its hint comes.
pub const HINT_AFTER: std::time::Duration = std::time::Duration::from_millis(450);

/// The hint of a panel, from frame to frame: which words are shown (and
/// on which surface), and which are waited for.
pub struct Hints<Surface> {
    pub shown: Option<(Surface, String)>,
    waiting: Option<(String, std::time::Instant)>,
}

impl<Surface> Default for Hints<Surface> {
    fn default() -> Self {
        Self {
            shown: None,
            waiting: None,
        }
    }
}

/// What is to be done about a panel's hint in this frame.
#[derive(Debug, PartialEq)]
pub enum HintStep<Surface> {
    Nothing,
    /// Put this one away.
    Close(Surface),
    /// Put the one shown away (if one is), and show these words.
    Open(Option<Surface>),
    /// Look again after this long.
    Wait(std::time::Duration),
}

impl<Surface: Copy> Hints<Surface> {
    /// `wanted`: the words of what the pointer rests on now.
    pub fn step(&mut self, wanted: Option<&str>, now: std::time::Instant) -> HintStep<Surface> {
        let Some(wanted) = wanted else {
            self.waiting = None;
            return match self.shown.take() {
                Some((surface, _)) => HintStep::Close(surface),
                None => HintStep::Nothing,
            };
        };
        if self
            .shown
            .as_ref()
            .is_some_and(|(_, words)| words == wanted)
        {
            return HintStep::Nothing;
        }
        // Once a hint is up, going on to the next thing shows its hint
        // at once; from nothing, the pointer has to rest first.
        let rested = match &self.waiting {
            Some((words, since)) if words == wanted => now.saturating_duration_since(*since),
            _ => {
                self.waiting = Some((wanted.to_string(), now));
                std::time::Duration::ZERO
            }
        };
        if self.shown.is_some() || rested >= HINT_AFTER {
            self.waiting = None;
            return HintStep::Open(self.shown.take().map(|(surface, _)| surface));
        }
        HintStep::Wait(HINT_AFTER - rested)
    }

    /// The hint that was to open (`HintStep::Open`) is not shown yet (what
    /// it shows is not there yet: a window's picture): it opens at the
    /// next step that still wants it, without the pointer resting anew.
    pub fn not_yet(&mut self, wanted: &str, now: std::time::Instant) {
        self.waiting = Some((
            wanted.to_string(),
            now.checked_sub(HINT_AFTER).unwrap_or(now),
        ));
    }
}

/// The command that shows a workspace.
pub fn show_workspace(name: &str) -> String {
    serde_json::json!({"command": "switch_workspace_selector", "selector": {"kind": "name", "value": name}}).to_string()
}

/// The command that shows the workspace of a tab on the tab's display:
/// by the display's name and the workspace's, whichever display has the
/// keyboard and whatever its place among the workspaces has become since
/// the panel was drawn. None for a tab that is not there.
/// The command that brings a window to the middle of this panel's
/// display, floating, or puts it back as it was.
pub fn centre_window(view: &View, window: u64) -> Option<String> {
    use gevrek_model::command::{DispatchCommand, MonitorTarget, WindowSelector};
    let display = view.place.name();
    let command = DispatchCommand::ToggleWindowCentered {
        window: WindowSelector::Handle(window as i64),
        target: if display.is_empty() {
            MonitorTarget::Primary
        } else {
            MonitorTarget::Name(display.to_string())
        },
    };
    serde_json::to_string(&command).ok()
}

pub fn show_tab(view: &View, index: usize) -> Option<String> {
    use gevrek_model::command::{DispatchCommand, MonitorTarget, WorkspaceSelector};
    let tab = view.tabs.get(index)?;
    let display = view.place.name();
    let command = if display.is_empty() {
        DispatchCommand::SwitchWorkspaceSelector {
            selector: WorkspaceSelector::Name(tab.name.clone()),
        }
    } else {
        DispatchCommand::FocusMonitorWorkspace {
            target: MonitorTarget::Name(display.to_string()),
            workspace: WorkspaceSelector::Name(tab.name.clone()),
        }
    };
    serde_json::to_string(&command).ok()
}

/// The panel of this id as the configuration has it, where it is on
/// this display (`PanelProfile::is_on`); with no id, the first panel
/// that is on it. `None` where that panel is not on that display. The
/// display is known by several names (what the window manager calls it,
/// its connector): a panel that names it by any of them is on it.
pub fn bar_on<'a>(
    bars: &'a [PanelProfile],
    panel: &str,
    display: &str,
    place: &gevrek_model::settings::DisplayRef,
) -> Option<&'a PanelProfile> {
    let mut place = place.clone();
    if !place.is_called(display) && !display.trim().is_empty() {
        place.names.push(display.trim().to_string());
    }
    bars.iter()
        .filter(|bar| panel.is_empty() || bar.is(panel))
        .find(|bar| bar.is_on(&place))
}

/// The command that shows a workspace of a display by its place among
/// the display's workspaces. On the display with the keyboard that is a
/// switch; on another the display is named, or the workspace of that
/// place on the display with the keyboard would be shown.
///
/// A workspace that has a name is shown by it, on its display: its place
/// among the display's may be another by the time the command is carried
/// out (a workspace before it closed, the configuration put them in
/// another order), its name is not. One without a name by its place.
pub fn show_workspace_at(display: &str, focused: bool, index: usize, name: &str) -> String {
    use gevrek_model::command::{DispatchCommand, MonitorTarget, WorkspaceSelector};
    let command = if !name.trim().is_empty() && !display.is_empty() {
        DispatchCommand::FocusMonitorWorkspace {
            target: MonitorTarget::Name(display.to_string()),
            workspace: WorkspaceSelector::Name(name.to_string()),
        }
    } else if focused {
        DispatchCommand::SwitchWorkspaceSelector {
            selector: WorkspaceSelector::Index(index),
        }
    } else {
        DispatchCommand::FocusMonitorWorkspace {
            target: MonitorTarget::Name(display.to_string()),
            workspace: WorkspaceSelector::Index(index),
        }
    };
    serde_json::to_string(&command).unwrap_or_default()
}

/// The command that gives the workspace with the keyboard a layout.
pub fn set_layout(layout: gevrek_model::layout::LayoutType) -> String {
    serde_json::to_string(&gevrek_model::command::DispatchCommand::SetLayout { layout })
        .unwrap_or_default()
}

/// A layout as the window manager's state names it.
pub fn layout_name(layout: gevrek_model::layout::LayoutType) -> String {
    serde_json::to_value(layout)
        .ok()
        .and_then(|value| value.as_str().map(str::to_string))
        .unwrap_or_default()
}

/// A layout's name as it is read: `MasterStack` is "Master stack".
pub fn layout_label(name: &str) -> String {
    let letters: Vec<char> = name.chars().collect();
    let mut label = String::new();
    for (index, letter) in letters.iter().enumerate() {
        // A word begins at a capital that follows a small letter.
        if index > 0 && letter.is_uppercase() && letters[index - 1].is_lowercase() {
            label.push(' ');
            label.extend(letter.to_lowercase());
        } else {
            label.push(*letter);
        }
    }
    label
}

/// The mark for what the window manager has to tell: `1 notice`.
pub fn notices_label(count: usize) -> String {
    format!("{count} notice{}", if count == 1 { "" } else { "s" })
}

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

/// A program's file as the buttons and the sounds are matched by: its
/// name, in small letters, without `.exe`.
pub fn program_file(path: &str) -> String {
    let name = path
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or_default()
        .to_lowercase();
    name.strip_suffix(".exe")
        .map(str::to_string)
        .unwrap_or(name)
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
            .map(|task| program_file(&task.facts.exe))
            .filter(|file| !file.is_empty())
            .collect();
        let playing: Vec<&Sound> = lively
            .sounds
            .iter()
            .filter(|sound| files.contains(&program_file(&sound.program)))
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

/// The icons of the tray. `from_right`: the layout runs from the right
/// (the first to come still stands first).
fn draw_tray(ui: &mut egui::Ui, shown: &Shown, ink: &Ink, asked: &mut Asked, from_right: bool) {
    let mut one = |item: &crate::tray::Item| {
        let (pressed, over, middle) = draw_tray_icon(ui, item, ink);
        if let Some((menu, anchor)) = pressed {
            asked.tray = Some((item.key.clone(), menu, anchor));
        }
        if over {
            asked.over_tray = Some(item.key.clone());
        }
        if middle {
            asked.tray_middle = Some(item.key.clone());
        }
    };
    if from_right {
        shown.tray.iter().rev().for_each(&mut one);
    } else {
        shown.tray.iter().for_each(&mut one);
    }
}

/// Who uses what, as the privacy mark shows it: what the system says, and
/// gevrek's own sharing of the screen.
pub fn in_use_shown(
    system: &gevrek_system::privacy::InUse,
    sharing: bool,
) -> gevrek_system::privacy::InUse {
    let mut in_use = system.clone();
    if sharing {
        in_use.screen.insert(0, SHARED_BY_GEVREK.to_string());
    }
    in_use
}

/// What gevrek's own sharing of the screen is called in the privacy mark.
pub const SHARED_BY_GEVREK: &str = "shared through gevrek";

/// The privacy mark's signs: each in use, in its colour.
fn privacy_signs(
    mark: &gevrek_model::settings::PrivacyMark,
    in_use: &gevrek_system::privacy::InUse,
) -> Vec<(&'static str, egui::Color32, &'static str)> {
    let rgb = |(red, green, blue): (u8, u8, u8)| egui::Color32::from_rgb(red, green, blue);
    [
        (
            !in_use.microphone.is_empty(),
            icons::MICROPHONE,
            mark.microphone_colour,
            "microphone",
        ),
        (
            !in_use.camera.is_empty(),
            icons::VIDEO_CAMERA,
            mark.camera_colour,
            "camera",
        ),
        (
            !in_use.screen.is_empty(),
            icons::SCREENCAST,
            mark.screen_colour,
            "screen",
        ),
    ]
    .into_iter()
    .filter(|(used, ..)| *used)
    .map(|(_, sign, colour, what)| (sign, rgb(colour), what))
    .collect()
}

/// What the privacy mark's hint says: who uses what.
pub fn privacy_hint(in_use: &gevrek_system::privacy::InUse) -> String {
    let mut lines = Vec::new();
    for (what, names) in [
        ("The microphone", &in_use.microphone),
        ("The camera", &in_use.camera),
        ("The screen", &in_use.screen),
    ] {
        if !names.is_empty() {
            lines.push(format!("{what}: {}", names.join(", ")));
        }
    }
    lines.push("A press lists them.".to_string());
    lines.join("\n")
}

/// Draw the privacy mark where anything is in use: its signs on a faint
/// ground, a press on it to be heard.
fn draw_privacy(
    ui: &mut egui::Ui,
    mark: &gevrek_model::settings::PrivacyMark,
    in_use: &gevrek_system::privacy::InUse,
    ink: &Ink,
) -> Option<egui::Response> {
    let signs = privacy_signs(mark, in_use);
    if signs.is_empty() {
        return None;
    }
    let mut text = egui::text::LayoutJob::default();
    for (at, (sign, colour, _)) in signs.iter().enumerate() {
        let gap = if at == 0 { 0.0 } else { 5.0 };
        text.append(
            sign,
            gap,
            egui::TextFormat {
                font_id: egui::FontId::proportional(13.0),
                color: *colour,
                ..Default::default()
            },
        );
    }
    let button = egui::Button::new(text)
        .fill(ink.text.gamma_multiply(0.12))
        .corner_radius(10);
    let response = ui.add(button).hint(privacy_hint(in_use));
    Some(response)
}

/// What is on a panel without being one of its modules, for as long as
/// there is something to say: the window manager's notices, and the keys'
/// mode when it is not the usual one.
fn draw_marks(ui: &mut egui::Ui, shown: &Shown, ink: &Ink, asked: &mut Asked) {
    // The tray, on a panel that gives it no place of its own.
    if !shown.bar.shows(PanelModule::Tray) {
        draw_tray(ui, shown, ink, asked, true);
    }
    // A film is being taken: said for as long as it is, and a press on
    // it ends it.
    if shown.recording {
        let red = egui::Color32::from_rgb(220, 60, 60);
        let words = if ink.upright { "" } else { "  recording" };
        let words = if ink.turned() { "recording" } else { words };
        let label = egui::RichText::new(format!("{}{words}", icons::RECORD))
            .size(12.5)
            .color(theme::readable(egui::Color32::WHITE, red, 4.5));
        let button = egui::Button::new(label).fill(red).corner_radius(10);
        if ui
            .add(button)
            .hint("The screen is being recorded. A press ends it.")
            .clicked()
        {
            asked.end_recording = true;
        }
    }
    // The microphone, the camera or the screen is in use: a sign for each,
    // in its colour; a press lists who uses them.
    if let Some(mark) = shown.privacy {
        let in_use = in_use_shown(&shown.system.privacy, shown.sharing);
        if let Some(response) = draw_privacy(ui, mark, &in_use, ink) {
            if response.clicked() {
                asked.privacy_menu = Some(response.rect);
            }
        }
    }
    // The screen is shared with an application: said for as long as it
    // is, and a press on it ends it. (Where the privacy mark is shown, it
    // says so.)
    if shown.sharing && shown.privacy.is_none() {
        let red = egui::Color32::from_rgb(220, 60, 60);
        let words = if ink.upright { "" } else { "  sharing" };
        let words = if ink.turned() { "sharing" } else { words };
        let label = egui::RichText::new(format!("{}{words}", icons::SCREENCAST))
            .size(12.5)
            .color(theme::readable(egui::Color32::WHITE, red, 4.5));
        let button = egui::Button::new(label).fill(red).corner_radius(10);
        let response = ui.add(button).hint(
            "The screen is being shared with an application. A press ends it, \
             one with the other button shows something else.",
        );
        if response.clicked() {
            asked.end_sharing = true;
        }
        if response.secondary_clicked() {
            asked.share_other = true;
        }
    }
    if shown.notices > 0 {
        let warning = egui::Color32::from_rgb(240, 180, 40);
        let label = egui::RichText::new(format!(
            "{}  {}",
            icons::WARNING,
            notices_label(shown.notices)
        ))
        .size(12.5)
        .color(theme::readable(egui::Color32::BLACK, warning, 4.5));
        let button = egui::Button::new(label).fill(warning).corner_radius(10);
        let response = ui.add(button);
        if response.clicked() {
            asked.notices = Some(response.rect);
        }
    }
    if !shown.mode.is_empty() {
        let label = egui::RichText::new(format!("keys: {}", shown.mode))
            .size(12.5)
            .color(theme::readable(egui::Color32::BLACK, ink.accent, 4.5));
        // A sign, not a button: nothing happens when it is pressed.
        egui::Frame::new()
            .fill(ink.accent)
            .corner_radius(10)
            .inner_margin(egui::Margin::symmetric(8, 2))
            .show(ui, |ui| ui.label(label));
    }
}

/// One icon of the tray. When it was pressed: whether its menu is asked
/// for, and where it stands.
/// An icon of the tray. What a press on it asks for (its menu or not,
/// and where a menu goes), whether the pointer is over it, and whether
/// the middle button was pressed on it.
fn draw_tray_icon(
    ui: &mut egui::Ui,
    item: &crate::tray::Item,
    ink: &Ink,
) -> (Option<(bool, egui::Rect)>, bool, bool) {
    let high = ui.max_rect().height();
    let side = ((high - 8.0).clamp(12.0, 20.0) * ink.size).min((high - 4.0).max(12.0));
    let response = match &item.picture {
        Some(picture) => {
            // The picture is given to the drawing once, and again when
            // the program shows another.
            // (Grey, where it is drawn in one colour.)
            let grey = ink.tint.is_some();
            let id = egui::Id::unique(("tray-icon", &item.key, grey));
            let kept: Option<(u64, egui::TextureHandle)> = ui.ctx().data(|data| data.get_temp(id));
            let texture = match kept {
                Some((stamp, texture)) if stamp == item.stamp => texture,
                _ => {
                    let pixels = if grey {
                        greyed(&picture.pixels)
                    } else {
                        picture.pixels.clone()
                    };
                    let image = egui::ColorImage::from_rgba_unmultiplied(
                        [picture.width as usize, picture.height as usize],
                        &pixels,
                    );
                    let texture = ui.ctx().load_texture(
                        format!("tray-{}", item.key),
                        image,
                        egui::TextureOptions::LINEAR,
                    );
                    ui.ctx()
                        .data_mut(|data| data.insert_temp(id, (item.stamp, texture.clone())));
                    texture
                }
            };
            let image = egui::Image::new((texture.id(), egui::vec2(side, side)))
                .tint(tinted(ink, egui::Color32::WHITE))
                .sense(egui::Sense::click());
            ui.add(image)
        }
        None => {
            let label = egui::RichText::new(item.letter())
                .font(ink.font(12.5))
                .color(ink.text);
            let button = egui::Button::new(label)
                .fill(ink.text.gamma_multiply(0.10))
                .corner_radius(10)
                .min_size(egui::vec2(side, side));
            ui.add(button)
        }
    };
    let response = if item.hint.is_empty() {
        response
    } else {
        response.hint(&item.hint)
    };
    // Its program wants to be looked at: a dot at the icon's corner.
    if item.attention {
        ui.painter().circle_filled(
            response.rect.right_top() + egui::vec2(-2.5, 2.5),
            3.5,
            egui::Color32::from_rgb(240, 180, 40),
        );
    }
    let pressed = if response.clicked() {
        Some((item.menu_only, response.rect))
    } else if response.secondary_clicked() {
        Some((true, response.rect))
    } else {
        None
    };
    (
        pressed,
        response.hovered(),
        response.clicked_by(egui::PointerButton::Middle),
    )
}

/// How high a line of a tray's menu is, and a separator in it, in points.
const TRAY_LINE: f32 = 28.0;
const TRAY_SEPARATOR: f32 = 9.0;

/// The line of a menu the keys are on, moved by the arrow keys among the
/// `count` lines of which `live` says whether one can be chosen; and
/// whether Enter (or the space key) chose it now. The menu remembers the
/// line between two frames; `fresh` forgets it (another menu is shown in
/// the same place).
pub fn menu_keys(
    context: &egui::Context,
    count: usize,
    live: impl Fn(usize) -> bool,
    fresh: bool,
) -> (Option<usize>, bool) {
    let id = egui::Id::unique("the line of a menu the keys are on");
    let mut on: Option<usize> = if fresh {
        None
    } else {
        context
            .data(|data| data.get_temp::<Option<usize>>(id))
            .flatten()
    };
    on = on.filter(|index| *index < count && live(*index));
    let pressed = |key| context.input_mut(|input| input.consume_key(egui::Modifiers::NONE, key));
    let step = |from: Option<usize>, forward: bool| -> Option<usize> {
        // The next line that can be chosen, round the ends.
        let start = match (from, forward) {
            (Some(index), true) => index + 1,
            (Some(index), false) => index + count - 1,
            (None, true) => 0,
            (None, false) => count.saturating_sub(1),
        };
        (0..count)
            .map(|offset| {
                if forward {
                    (start + offset) % count
                } else {
                    (start + count - offset % count) % count
                }
            })
            .find(|index| live(*index))
    };
    if count > 0 {
        if pressed(egui::Key::ArrowDown) {
            on = step(on, true);
        }
        if pressed(egui::Key::ArrowUp) {
            on = step(on, false);
        }
        if pressed(egui::Key::Home) {
            on = step(None, true);
        }
        if pressed(egui::Key::End) {
            on = step(None, false);
        }
    }
    let chosen = on.is_some() && (pressed(egui::Key::Enter) || pressed(egui::Key::Space));
    context.data_mut(|data| data.insert_temp(id, on));
    (on, chosen)
}

/// Whether the Escape key asks a menu to go.
pub fn menu_escape(context: &egui::Context) -> bool {
    context.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
}

/// The mark of the line of a menu the keys are on: an edge around it.
fn menu_mark(ui: &egui::Ui, line: egui::Rect, palette: &theme::Palette) {
    ui.painter().rect_stroke(
        line,
        6,
        egui::Stroke::new(1.5, palette.accent),
        egui::StrokeKind::Inside,
    );
}

/// How large one menu of a tray's icon is, in points: `back` when it is
/// a submenu, which has a line that leads back above its own.
fn tray_lines_size(entries: &[crate::tray::Entry], back: bool) -> egui::Vec2 {
    let marked = entries.iter().any(|entry| entry.toggle.is_some());
    let pictured = entries.iter().any(|entry| entry.picture.is_some());
    // About how wide the longest line is written, with what stands
    // before and after it.
    let widest = entries
        .iter()
        .map(|entry| {
            7.5 * entry.label.chars().count() as f32
                + if entry.keys.is_empty() {
                    0.0
                } else {
                    18.0 + 7.0 * entry.keys.chars().count() as f32
                }
                + if entry.submenu { 18.0 } else { 0.0 }
        })
        .fold(0.0, f32::max);
    // Each line is two points apart from the next.
    let height: f32 = entries
        .iter()
        .map(|entry| {
            2.0 + if entry.separator {
                TRAY_SEPARATOR
            } else {
                TRAY_LINE
            }
        })
        .sum::<f32>()
        + if back { TRAY_LINE + 2.0 } else { 0.0 };
    egui::vec2(
        40.0 + widest + if marked { 22.0 } else { 0.0 } + if pictured { 22.0 } else { 0.0 },
        12.0 + height,
    )
}

/// How large the menu of a tray's icon is, in points: as large as the
/// largest of the menu and its submenus, each of which is shown in the
/// same place.
pub fn tray_menu_size(menu: &crate::tray::Node) -> egui::Vec2 {
    fn largest(menu: &crate::tray::Node, back: bool, size: &mut egui::Vec2) {
        *size = size.max(tray_lines_size(&crate::tray::lines(menu), back));
        for child in menu.children.iter().filter(|child| child.visible) {
            if !child.children.is_empty() {
                largest(child, true, size);
            }
        }
    }
    let mut size = egui::Vec2::ZERO;
    largest(menu, false, &mut size);
    egui::vec2(size.x.clamp(160.0, 420.0), size.y.clamp(40.0, 600.0))
}

/// What was done in the menu of a tray's icon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayMenuAsk {
    /// A line was pressed: its number.
    Press(i32),
    /// A submenu was opened: its number.
    Open(i32),
}

/// The menu of a tray's icon: the lines its program gives, with their
/// pictures, marks and keys. A line with a submenu opens it in the menu's
/// place (`path`: the submenus gone down into), under a line that leads
/// back. What was done, if anything.
pub fn tray_menu(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    menu: &crate::tray::Node,
    path: &mut Vec<i32>,
) -> Option<TrayMenuAsk> {
    use crate::tray::Toggle;
    // (A submenu that is gone since: as far as the path still holds.)
    let (shown, held) = menu.at(path);
    path.truncate(held);
    let entries = crate::tray::lines(shown);
    let heading = (!path.is_empty()).then(|| crate::tray::plain(&shown.label));
    let mut asked = None;
    let mut back = ui
        .ctx()
        .input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowLeft))
        && !path.is_empty();
    // The keys: the arrows go from line to line, Enter chooses, the
    // right arrow opens a submenu (the left one leads back).
    let level = egui::Id::unique("the menu of a tray's icon that was shown last");
    let fresh = ui.ctx().data(|data| data.get_temp::<i32>(level)) != Some(shown.id);
    ui.ctx().data_mut(|data| data.insert_temp(level, shown.id));
    let (on, chose) = menu_keys(
        ui.ctx(),
        entries.len(),
        |index| !entries[index].separator && entries[index].enabled,
        fresh,
    );
    let right = ui
        .ctx()
        .input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowRight));
    if let Some(entry) = on.and_then(|index| entries.get(index)) {
        if entry.submenu && (chose || right) {
            asked = Some(TrayMenuAsk::Open(entry.id));
        } else if chose {
            asked = Some(TrayMenuAsk::Press(entry.id));
        }
    }
    egui::CentralPanel::default()
        .frame(
            egui::Frame::new()
                .fill(palette.surface)
                .inner_margin(egui::Margin::same(6)),
        )
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            let font = egui::FontId::proportional(13.0);
            // In a submenu: its name, and a press leads back.
            if let Some(heading) = &heading {
                let (line, response) = ui.allocate_exact_size(
                    egui::vec2(ui.available_width(), TRAY_LINE),
                    egui::Sense::click(),
                );
                if response.hovered() {
                    ui.painter()
                        .rect_filled(line, 6, palette.text.gamma_multiply(0.10));
                }
                ui.painter().text(
                    egui::pos2(line.left() + 10.0, line.center().y),
                    egui::Align2::LEFT_CENTER,
                    format!("{}  {heading}", icons::CARET_LEFT),
                    font.clone(),
                    palette.muted,
                );
                if response.clicked() {
                    back = true;
                }
            }
            // Room for the marks and the pictures only where a line has one.
            let marked = entries.iter().any(|entry| entry.toggle.is_some());
            let pictured = entries.iter().any(|entry| entry.picture.is_some());
            for (index, entry) in entries.iter().enumerate() {
                if entry.separator {
                    let (line, _) = ui.allocate_exact_size(
                        egui::vec2(ui.available_width(), TRAY_SEPARATOR),
                        egui::Sense::hover(),
                    );
                    ui.painter().rect_filled(
                        line.shrink2(egui::vec2(4.0, (TRAY_SEPARATOR - 1.0) / 2.0)),
                        0,
                        palette.muted.gamma_multiply(0.35),
                    );
                    continue;
                }
                // A line its program has switched off is read, not pressed.
                let live = entry.enabled;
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
                let mut left = line.left() + 10.0;
                if marked {
                    let mark = match entry.toggle {
                        Some((Toggle::Check, true)) => icons::CHECK,
                        Some((Toggle::Radio, true)) => "•",
                        _ => "",
                    };
                    ui.painter().text(
                        egui::pos2(left + 7.0, line.center().y),
                        egui::Align2::CENTER_CENTER,
                        mark,
                        font.clone(),
                        ink,
                    );
                    left += 22.0;
                }
                if pictured {
                    if let Some(picture) = &entry.picture {
                        // Given to the drawing once for as long as the
                        // menu is shown (a menu's pictures do not change
                        // under the pointer).
                        let id = egui::Id::unique(("tray-line", shown.id, entry.id));
                        let kept: Option<egui::TextureHandle> =
                            ui.ctx().data(|data| data.get_temp(id));
                        let texture = kept.unwrap_or_else(|| {
                            let image = egui::ColorImage::from_rgba_unmultiplied(
                                [picture.width as usize, picture.height as usize],
                                &picture.pixels,
                            );
                            let texture = ui.ctx().load_texture(
                                format!("tray-line-{}-{}", shown.id, entry.id),
                                image,
                                egui::TextureOptions::LINEAR,
                            );
                            ui.ctx()
                                .data_mut(|data| data.insert_temp(id, texture.clone()));
                            texture
                        });
                        let place = egui::Rect::from_center_size(
                            egui::pos2(left + 8.0, line.center().y),
                            egui::vec2(16.0, 16.0),
                        );
                        let whole =
                            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
                        let tint = if live {
                            egui::Color32::WHITE
                        } else {
                            egui::Color32::from_white_alpha(110)
                        };
                        ui.painter().image(texture.id(), place, whole, tint);
                    }
                    left += 22.0;
                }
                ui.painter().text(
                    egui::pos2(left, line.center().y),
                    egui::Align2::LEFT_CENTER,
                    &entry.label,
                    font.clone(),
                    ink,
                );
                // At the right: that it leads on, or its keys.
                if entry.submenu {
                    ui.painter().text(
                        egui::pos2(line.right() - 10.0, line.center().y),
                        egui::Align2::RIGHT_CENTER,
                        icons::CARET_RIGHT,
                        font.clone(),
                        ink,
                    );
                } else if !entry.keys.is_empty() {
                    ui.painter().text(
                        egui::pos2(line.right() - 10.0, line.center().y),
                        egui::Align2::RIGHT_CENTER,
                        &entry.keys,
                        egui::FontId::proportional(12.0),
                        palette.muted,
                    );
                }
                if response.clicked() {
                    asked = Some(if entry.submenu {
                        TrayMenuAsk::Open(entry.id)
                    } else {
                        TrayMenuAsk::Press(entry.id)
                    });
                }
            }
        });
    if back {
        path.pop();
        ui.ctx().request_repaint();
        return None;
    }
    if let Some(TrayMenuAsk::Open(id)) = asked {
        path.push(id);
        ui.ctx().request_repaint();
    }
    asked
}

/// What a cell of the panel shows before its words.
#[derive(Clone, Copy)]
enum Sign<'a> {
    Layout(gevrek_model::layout::LayoutType),
    None,
    /// A sign of the icon font.
    Font(&'a str),
    /// One of the brand's own, and the icon font's for where that cannot
    /// be drawn.
    Brand(BrandIcon, &'a str),
}

/// How a cell is drawn.
struct Cell<'a> {
    sign: Sign<'a>,
    /// Its words: beside the sign, or under it (smaller) down a side.
    words: Option<&'a str>,
    colour: egui::Color32,
    /// A ground it has always (one that is pressed lights up besides).
    fill: Option<egui::Color32>,
    /// It is a button.
    pressed: bool,
}

impl Ink {
    /// The font of words this many points large on the panel, as large
    /// as they are drawn here.
    fn font(&self, points: f32) -> egui::FontId {
        match self.face {
            Some(face) => egui::FontId::new(points * self.size, face.egui_family()),
            None => self.sign_font(points),
        }
    }

    /// The font of signs: never a module's own, which may have other
    /// pictures at the icon font's places.
    fn sign_font(&self, points: f32) -> egui::FontId {
        egui::FontId::proportional(points * self.size)
    }

    /// This drawn with a module's own look over it.
    fn with_look(
        &self,
        context: &egui::Context,
        look: Option<&gevrek_model::settings::ModuleLook>,
    ) -> Ink {
        let Some(look) = look else {
            return *self;
        };
        let rgb = |(red, green, blue): (u8, u8, u8)| egui::Color32::from_rgb(red, green, blue);
        Ink {
            text: look.colour.map_or(self.text, rgb),
            icon: look.icon_colour.map(rgb).or(self.icon),
            face: gevrek_ui::fonts::family(context, &look.font).or(self.face),
            size: self.size * look.size.clamp(50, 200) as f32 / 100.0,
            peek: None,
            ..*self
        }
    }

    /// Words are written turned a quarter here: down a side, and wanted so.
    fn turned(&self) -> bool {
        self.upright && self.side == gevrek_model::settings::SideText::Rotated
    }

    /// Words are kept short here (a number without its sign, a few
    /// letters of a name): down a side, where they are not turned.
    fn short(&self) -> bool {
        self.upright && self.side != gevrek_model::settings::SideText::Rotated
    }

    /// No words at all here: down a side, the signs alone.
    fn signs_only(&self) -> bool {
        self.upright && self.side == gevrek_model::settings::SideText::Signs
    }
}

/// The size of the words on a panel down a side where they are turned.
const TURNED_SIZE: f32 = 12.0;

/// Paint words turned a quarter, read from the top down: in the column
/// whose middle is `centre_x`, from `top` on. (They take as much of the
/// panel's length as they are wide, and as much of its thickness as
/// they are high.)
fn paint_turned(
    painter: &egui::Painter,
    words: std::sync::Arc<egui::Galley>,
    centre_x: f32,
    top: f32,
    colour: egui::Color32,
) {
    // (Turned about its upper left corner, which is the upper right one
    // of the place the turned words take.)
    let at = egui::pos2(centre_x + words.size().y / 2.0, top);
    painter.add(
        egui::epaint::TextShape::new(at, words, colour).with_angle(std::f32::consts::FRAC_PI_2),
    );
}

/// How thick the modules of a panel are across it, by the panel's own
/// thickness: a low panel has low modules.
fn across_of(ui: &egui::Ui, upright: bool) -> f32 {
    if upright {
        (ui.max_rect().width() - 8.0).clamp(16.0, 64.0)
    } else {
        (ui.max_rect().height() - 10.0).clamp(14.0, 30.0)
    }
}

/// One cell of the panel: a sign, words, or both, on a rounded ground
/// that lights under the pointer where it is a button. Along a panel
/// that lies, the words stand beside the sign; down a side they stand
/// under it, smaller, and the cell is as wide as the panel.
fn cell(ui: &mut egui::Ui, ink: &Ink, cell: &Cell) -> egui::Response {
    let across = across_of(ui, ink.upright);
    let turned = ink.turned();
    // (Everything in it as large as the module is drawn.)
    let k = ink.size;
    let font = ink.font(if turned {
        TURNED_SIZE
    } else if ink.upright {
        10.5
    } else {
        12.5
    });
    let has_sign = !matches!(cell.sign, Sign::None);
    // Peeking: how far its words are out, from whether the pointer was on
    // it (along a panel at the top or the bottom, a sign with words).
    let peek_id = ink.peek.unwrap_or(egui::Id::NULL);
    let peeking = ink.peek.is_some()
        && !ink.upright
        && has_sign
        && cell.words.is_some_and(|words| !words.is_empty());
    let out = if peeking {
        // (On it in the frame before: any of the module's cells.)
        let frame = ui.ctx().cumulative_frame_nr();
        let was = ui
            .ctx()
            .data(|data| data.get_temp::<(u64, bool)>(peek_id))
            .is_some_and(|(when, on)| on && when + 1 >= frame);
        let time = moving(ui, 0.16);
        ui.ctx()
            .animate_bool_with_time(peek_id.with("out"), was, time)
    } else {
        1.0
    };
    let words = cell
        .words
        .filter(|words| !words.is_empty())
        // (The signs alone: no words beside a sign. Words that have no
        // sign are all the cell says, and stay.)
        .filter(|_| !(ink.signs_only() && has_sign))
        .map(|words| {
            ui.painter()
                .layout_no_wrap(words.to_string(), font, cell.colour.gamma_multiply(out))
        });
    let size = if turned {
        // The sign, and under it the words, turned: as long as they are.
        let high = 5.0 * k
            + if has_sign { 17.0 * k } else { 0.0 }
            + words.as_ref().map_or(0.0, |words| {
                words.size().x + if has_sign { 3.0 * k } else { 0.0 }
            })
            + 5.0 * k;
        egui::vec2(across, high.max(22.0 * k))
    } else if ink.upright {
        let high = 5.0 * k
            + if has_sign { 17.0 * k } else { 0.0 }
            + words.as_ref().map_or(0.0, |words| words.size().y + 1.0 * k)
            + 5.0 * k;
        egui::vec2(across, high.max(22.0 * k))
    } else {
        let wide = match (&words, has_sign) {
            (Some(words), true) => (8.0 + 16.0 + 5.0) * k + words.size().x + 8.0 * k,
            (Some(words), false) => 9.0 * k + words.size().x + 9.0 * k,
            (None, _) => across.max(26.0 * k),
        };
        // (Peeking: from the sign alone to all of it.)
        let alone = across.max(26.0 * k);
        egui::vec2(alone + (wide - alone) * out, across)
    };
    let sense = if cell.pressed {
        egui::Sense::click()
    } else {
        egui::Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(size, sense);
    if peeking {
        // (Not where it is measured, off where nothing is seen.)
        if ui.is_visible() && ui.rect_contains_pointer(rect) {
            let frame = ui.ctx().cumulative_frame_nr();
            ui.ctx()
                .data_mut(|data| data.insert_temp(peek_id, (frame, true)));
        }
    }
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let lit = cell.pressed && (response.hovered() || response.has_focus());
    if let Some(fill) = cell.fill {
        ui.painter().rect_filled(rect, 8.0, fill);
    }
    if cell.pressed {
        let t =
            ui.ctx()
                .animate_bool_with_time(response.id.with("panel hover"), lit, moving(ui, 0.12));
        if t > 0.0 {
            let strength = if response.is_pointer_button_down_on() {
                0.23
            } else {
                0.13
            };
            ui.painter()
                .rect_filled(rect, 8., ink.text.gamma_multiply(strength * t));
        }
    }
    let sign_at = if ink.upright {
        egui::pos2(
            rect.center().x,
            if words.is_some() {
                rect.top() + (5.0 + 8.5) * k
            } else {
                rect.center().y
            },
        )
    } else if words.is_some() {
        // (Peeking: from the middle of the sign's room to its place.)
        let alone = across.max(26.0 * k) / 2.0;
        let x = alone + ((8.0 + 8.0) * k - alone) * out;
        egui::pos2(rect.left() + x, rect.center().y)
    } else {
        rect.center()
    };
    // (Its signs in a colour of their own, where they would be in the
    // words' colour.)
    let sign_colour = match ink.icon {
        Some(icon) if cell.colour == ink.text => icon,
        _ => cell.colour,
    };
    let font_sign = |ui: &egui::Ui, sign: &str| {
        ui.painter().text(
            sign_at,
            egui::Align2::CENTER_CENTER,
            sign,
            ink.sign_font(16.0),
            sign_colour,
        );
    };
    match cell.sign {
        Sign::None => {}
        Sign::Font(sign) => font_sign(ui, sign),
        Sign::Layout(layout) => crate::layout_picker::diagram(
            ui.painter(),
            egui::Rect::from_center_size(sign_at, egui::vec2(17., 14.) * k),
            layout,
            sign_colour,
            sign_colour.gamma_multiply(0.57),
        ),
        Sign::Brand(icon, or) => {
            match gevrek_ui::brand_icons::image(ui.ctx(), icon, 15.0 * k, sign_colour) {
                Some(image) => image.paint_at(
                    ui,
                    egui::Rect::from_center_size(sign_at, egui::Vec2::splat(15.0 * k)),
                ),
                None => font_sign(ui, or),
            }
        }
    }
    if let (Some(words), true) = (&words, turned) {
        let top = rect.top() + 5.0 * k + if has_sign { (17.0 + 3.0) * k } else { 0.0 };
        // (In the middle of what room there is, where the cell is longer
        // than its words: one that is 22 high at the least.)
        let room = rect.bottom() - 5.0 * k - top;
        let top = top + ((room - words.size().x) / 2.0).max(0.0);
        paint_turned(
            ui.painter(),
            words.clone(),
            rect.center().x,
            top,
            cell.colour,
        );
        return response;
    }
    if let Some(words) = words {
        let at = if ink.upright {
            egui::pos2(
                rect.center().x - words.size().x / 2.0,
                if has_sign {
                    rect.top() + (5.0 + 17.0 + 1.0) * k
                } else {
                    rect.center().y - words.size().y / 2.0
                },
            )
        } else {
            egui::pos2(
                rect.left()
                    + if has_sign {
                        (8.0 + 16.0 + 5.0) * k
                    } else {
                        9.0 * k
                    },
                rect.center().y - words.size().y / 2.0,
            )
        };
        // (Peeking, the words do not reach past the cell.)
        if out > 0.01 {
            ui.painter()
                .with_clip_rect(rect.intersect(ui.clip_rect()))
                .galley(at, words, cell.colour);
        }
    }
    response
}

/// The workspaces module, in the style the panel asks for
/// (`workspaces.style`): tabs with their names, small pills
/// the shown one long, names alone, or dots the shown one a pill with
/// the picture of the program that has the keyboard. In each, the shown
/// one, one with windows, an empty one and one that asks for attention
/// have colours of their own; a press shows one, the other button
/// renames it.
fn draw_workspaces(ui: &mut egui::Ui, shown: &Shown, ink: &Ink, asked: &mut Asked) {
    use gevrek_model::settings::WorkspaceStyle as Style;
    let (bar, view, text) = (shown.bar, shown.view, ink.text);
    let look = &bar.workspaces;
    let upright = ink.upright;
    let across = across_of(ui, upright);
    let k = ink.size;
    let rgb = |(red, green, blue): (u8, u8, u8)| egui::Color32::from_rgb(red, green, blue);
    let shown_colour = look.shown_colour.map_or(ink.accent, rgb);
    let windows_colour = look.windows_colour.map_or(text, rgb);
    let empty_colour = look.empty_colour.map_or(text.gamma_multiply(0.45), rgb);
    let urgent_colour = look
        .urgent_colour
        .map_or(egui::Color32::from_rgb(235, 90, 70), rgb);
    // (Along the panel, across it.)
    let along = |long: f32, thick: f32| {
        if upright {
            egui::vec2(thick, long)
        } else {
            egui::vec2(long, thick)
        }
    };
    // Which are shown: not the empty ones where they are left out.
    let tabs: Vec<(usize, &Tab)> = view
        .tabs
        .iter()
        .enumerate()
        .filter(|(_, tab)| !(look.hide_empty && tab.windows == 0 && !tab.shown))
        .collect();
    let name_of = |tab: &Tab| {
        let said = if ink.short() {
            short_name(&tab.label)
        } else {
            tab.label.clone()
        };
        if look.label_length > 0 {
            said.chars().take(look.label_length as usize).collect()
        } else {
            said
        }
    };
    // Its colour by how it stands: one that asks for attention first.
    let colour_of = |tab: &Tab| {
        if tab.urgent && !tab.shown {
            urgent_colour
        } else if tab.shown {
            shown_colour
        } else if tab.windows > 0 {
            windows_colour
        } else {
            empty_colour
        }
    };
    // The picture of the program that has the keyboard where it is shown.
    let context = ui.ctx().clone();
    let focused_picture = || {
        view.tasks
            .iter()
            .find(|task| task.focused)
            .and_then(|task| task_picture(&context, &task.icon, false))
    };
    let gap = match look.style {
        Style::Tabs => 2.0,
        Style::Minimal => 4.0,
        Style::Pills | Style::Focus => 5.0,
    } * k;
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing = egui::Vec2::splat(gap);
        for (place, (index, tab)) in tabs.iter().enumerate() {
            let (index, tab) = (*index, *tab);
            // (Words between two names, where it has them.)
            if let (true, Some(between)) = (
                place > 0 && matches!(look.style, Style::Tabs | Style::Minimal),
                look.separator.as_deref().filter(|words| !words.is_empty()),
            ) {
                let words = ui.painter().layout_no_wrap(
                    between.to_string(),
                    ink.font(12.0),
                    text.gamma_multiply(0.4),
                );
                let (rect, _) = ui.allocate_exact_size(
                    along(
                        if upright {
                            words.size().y
                        } else {
                            words.size().x
                        } + 2.0,
                        across,
                    ),
                    egui::Sense::hover(),
                );
                ui.painter().galley(
                    rect.center() - words.size() / 2.0,
                    words,
                    text.gamma_multiply(0.4),
                );
            }
            let colour = colour_of(tab);
            let response = match look.style {
                Style::Tabs | Style::Minimal => {
                    let tabs = look.style == Style::Tabs;
                    // (On the shown one's fill, words that read on it.)
                    let words_colour = if tabs && tab.shown {
                        theme::readable(egui::Color32::BLACK, shown_colour, 4.5)
                    } else {
                        colour
                    };
                    let words =
                        ui.painter()
                            .layout_no_wrap(name_of(tab), ink.font(12.5), words_colour);
                    let size = if ink.turned() {
                        egui::vec2(across, (words.size().x + 16.0 * k).max(26.0 * k))
                    } else if upright {
                        egui::vec2(across, 26.0 * k)
                    } else if tabs {
                        egui::vec2((words.size().x + 18.0 * k).max(28.0 * k), across)
                    } else {
                        egui::vec2(words.size().x + 8.0 * k, across)
                    };
                    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
                    if tabs && tab.shown {
                        ui.painter().rect_filled(
                            rect,
                            rect.height().min(rect.width()) / 2.,
                            shown_colour,
                        );
                    } else if response.hovered() {
                        ui.painter()
                            .rect_filled(rect, 7.0, text.gamma_multiply(0.12));
                    }
                    if ink.turned() {
                        paint_turned(
                            ui.painter(),
                            words.clone(),
                            rect.center().x,
                            rect.center().y - words.size().x / 2.0,
                            words_colour,
                        );
                    } else {
                        ui.painter().galley(
                            rect.center() - words.size() / 2.0,
                            words,
                            words_colour,
                        );
                    }
                    // (A dot under one with windows, or one that asks
                    // for attention; the names alone: under the shown
                    // one, a line.)
                    if tabs && !tab.shown && (tab.windows > 0 || tab.urgent) {
                        let dot = if ink.turned() {
                            egui::pos2(rect.left() + 3.0, rect.center().y)
                        } else {
                            egui::pos2(rect.center().x, rect.bottom() - 3.0)
                        };
                        if tab.urgent {
                            ui.painter().circle_filled(dot, 2.0 * k, urgent_colour);
                        } else {
                            let length = (3.0 + 2.0 * tab.windows.min(5) as f32) * k;
                            let dash = egui::Rect::from_center_size(
                                dot,
                                if ink.turned() {
                                    egui::vec2(2.5 * k, length)
                                } else {
                                    egui::vec2(length, 2.5 * k)
                                },
                            );
                            ui.painter()
                                .rect_filled(dash, 2.0, text.gamma_multiply(0.6));
                        }
                    }
                    if !tabs && tab.shown && !upright {
                        let line = egui::Rect::from_center_size(
                            egui::pos2(rect.center().x, rect.bottom() - 4.0),
                            egui::vec2((rect.width() - 8.0 * k).max(4.0), 2.0),
                        );
                        ui.painter().rect_filled(line, 1.0, shown_colour);
                    }
                    response
                }
                Style::Pills | Style::Focus => {
                    let focus = look.style == Style::Focus;
                    let picture = (focus && tab.shown).then(focused_picture).flatten();
                    let thick = if focus { 7.0 } else { 8.0 } * k;
                    let thick = if picture.is_some() { 18.0 * k } else { thick };
                    // The shown one is long; it grows there, the one
                    // before shrinks: the pill slides.
                    let wanted = if tab.shown {
                        if focus {
                            if picture.is_some() {
                                34.0
                            } else {
                                22.0
                            }
                        } else {
                            26.0
                        }
                    } else if focus {
                        7.0
                    } else {
                        10.0
                    } * k;
                    let long = ui.ctx().animate_value_with_time(
                        egui::Id::unique(("panel-workspace-pill", shown.output, &tab.name)),
                        wanted,
                        // (Still where less motion is wanted.)
                        moving(ui, 0.18),
                    );
                    let (rect, response) =
                        ui.allocate_exact_size(along(long, across), egui::Sense::click());
                    let pill = egui::Rect::from_center_size(rect.center(), along(long, thick));
                    let fill = if response.hovered() && !tab.shown {
                        colour.gamma_multiply(0.8)
                    } else {
                        colour
                    };
                    ui.painter().rect_filled(pill, thick / 2.0, fill);
                    if let Some(picture) = picture {
                        let side = thick - 4.0 * k;
                        ui.painter().image(
                            picture.id(),
                            egui::Rect::from_center_size(pill.center(), egui::Vec2::splat(side)),
                            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                            egui::Color32::WHITE,
                        );
                    }
                    response
                }
            };
            let response = response.hint(format!(
                "Workspace {}{}. Right-click to rename.",
                tab.name,
                if tab.urgent {
                    ", asking for attention"
                } else {
                    ""
                }
            ));
            if response.clicked() && !tab.shown {
                asked.show = Some(index);
            }
            if response.secondary_clicked() {
                asked.rename = Some(index);
            }
        }
    });
}

/// A name in as few letters as a narrow place has room for: a number as
/// it is, else its first two letters.
fn short_name(name: &str) -> String {
    let name = name.trim();
    if name.chars().all(|letter| letter.is_ascii_digit()) {
        return name.chars().take(3).collect();
    }
    let mut letters = name.chars().filter(|letter| !letter.is_whitespace());
    match letters.next() {
        Some(first) => first
            .to_uppercase()
            .chain(letters.next().into_iter().flat_map(char::to_lowercase))
            .collect(),
        None => String::new(),
    }
}

/// A small meter in the cell's padding, away from the label. Its
/// identifier belongs to the visible cell, never to the sizing pass.
fn meter(ui: &egui::Ui, ink: &Ink, response: &egui::Response, percent: u32, colour: egui::Color32) {
    let rect = response.rect;
    if !ui.is_rect_visible(rect) || rect.width().min(rect.height()) < 24. * ink.size {
        return;
    }
    let level = ui
        .ctx()
        .animate_value_with_time(
            response.id.with("level"),
            percent.min(100) as f32 / 100.,
            moving(ui, 0.14),
        )
        .clamp(0., 1.);
    let k = ink.size;
    let (a, b) = if ink.upright {
        (
            rect.left_bottom() + egui::vec2(1.8, -6.) * k,
            rect.left_top() + egui::vec2(1.8, 6.) * k,
        )
    } else {
        (
            rect.left_bottom() + egui::vec2(7., -1.8) * k,
            rect.right_bottom() + egui::vec2(-7., -1.8) * k,
        )
    };
    let stroke = |c| egui::Stroke::new(1.8 * k, c);
    ui.painter()
        .line_segment([a, b], stroke(ink.text.gamma_multiply(0.16)));
    if level > 0. {
        ui.painter()
            .line_segment([a, a + (b - a) * level], stroke(colour));
    }
}

/// One module, wherever it stands.
fn draw_module(
    ui: &mut egui::Ui,
    module: &PanelModule,
    shown: &Shown,
    ink: &Ink,
    asked: &mut Asked,
) {
    if !works_here(module) {
        return;
    }
    let (bar, view, text) = (shown.bar, shown.view, ink.text);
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
    let quiet = text.gamma_multiply(0.55);
    // A cell that only says something, and one that is pressed.
    fn says<'a>(sign: Sign<'a>, words: Option<&'a str>, colour: egui::Color32) -> Cell<'a> {
        Cell {
            sign,
            words,
            colour,
            fill: None,
            pressed: false,
        }
    }
    // (A copy is drawn as what it is a copy of, with its own settings.)
    let name = module.key();
    match &module.kind() {
        PanelModule::Launcher => {
            // gevrek's mark is the launcher's button: the one for a dark
            // ground where the panel's words are light, and the other way
            // round. (Where the picture cannot be read: the glass.)
            let on_dark = theme::luminance(text) > 0.5;
            let side = ((across - 4.0).clamp(12.0, 22.0) * ink.size).min(across);
            let button = match gevrek_ui::brand::mark(ui.ctx(), on_dark, side) {
                Some(mark) => {
                    let (rect, response) = ui.allocate_exact_size(
                        along(across.max(26.0 * ink.size)),
                        egui::Sense::click(),
                    );
                    if !ui.is_rect_visible(rect) {
                        return;
                    }
                    let hover = ui.ctx().animate_bool_with_time(
                        response.id.with("launcher hover"),
                        response.hovered(),
                        moving(ui, 0.16),
                    );
                    ui.painter().rect(
                        rect,
                        9.,
                        ink.accent.gamma_multiply(0.11 + 0.13 * hover),
                        egui::Stroke::new(1., ink.accent.gamma_multiply(0.23 + 0.35 * hover)),
                        egui::StrokeKind::Inside,
                    );
                    let side = side * (0.90 + 0.1 * hover);
                    ui.painter().image(
                        mark.id(),
                        egui::Rect::from_center_size(rect.center(), egui::Vec2::splat(side)),
                        egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                        egui::Color32::WHITE,
                    );
                    response
                }
                None => cell(
                    ui,
                    ink,
                    &Cell {
                        pressed: true,
                        ..says(
                            Sign::Brand(BrandIcon::Launcher, icons::MAGNIFYING_GLASS),
                            None,
                            text,
                        )
                    },
                ),
            };
            let button = button.hint("Launcher");
            if button.clicked() {
                asked.pressed = Some(PanelModule::Launcher);
            }
            // The other button: the system's own tools (on Windows, what
            // the other button on its Start button offers).
            if button.secondary_clicked() {
                asked.launcher_menu = Some(button.rect);
            }
        }
        PanelModule::Workspaces => draw_workspaces(ui, shown, ink, asked),
        PanelModule::Layout if !view.layout.is_empty() => {
            // The layout, and a press on it the menu of them: its sign,
            // the word as a hint, and beside the sign where the panel
            // says so (`layout_text`; not where words are short).
            let said = if view.floating {
                "Floating".to_string()
            } else {
                layout_label(&view.layout)
            };
            let response = cell(
                ui,
                ink,
                &Cell {
                    sign: crate::layout_picker::lookup(if view.floating {
                        "Floating"
                    } else {
                        &view.layout
                    })
                    .map_or(Sign::Font(icons::SQUARES_FOUR), Sign::Layout),
                    words: (bar.layout_text && !ink.short()).then_some(said.as_str()),
                    colour: text,
                    fill: Some(ink.accent.gamma_multiply(0.11)),
                    pressed: true,
                },
            )
            .hint(format!("Layout: {said}. A press chooses another."));
            if response.clicked() {
                asked.layout_menu = Some(response.rect);
            }
        }
        // Down a side a title runs down it, turned, in a place as long as
        // `title_width` (as long as it is where that is 0, but never more
        // than a third of a screen): one that is longer ends in "…".
        PanelModule::Title if !view.title.is_empty() && ink.turned() => {
            let colour = text.gamma_multiply(if view.focused { 0.95 } else { 0.55 });
            // (Not by the room its group has just now: the group is placed
            // by how long it was the last time, which is nothing before
            // the title was ever drawn. By the display: never more than
            // two fifths of how high the panel is.)
            let most = if bar.title_width == 0 {
                360.0
            } else {
                bar.title_width as f32
            }
            .min(ui.ctx().content_rect().height() * 0.4)
            // (And by what its group may take: in the middle of a panel,
            // what the ends leave it.)
            .min(ink.room);
            if most < 48.0 {
                return;
            }
            let title: String = view.title.chars().take(200).collect();
            let mut job =
                egui::text::LayoutJob::simple_singleline(title, ink.font(TURNED_SIZE), colour);
            job.wrap = egui::text::TextWrapping::truncate_at_width(most - 8.0);
            let words = ui.painter().layout_job(job);
            let long = if bar.title_width == 0 {
                words.size().x + 8.0
            } else {
                most
            }
            .min(most);
            let (rect, _) = ui.allocate_exact_size(egui::vec2(across, long), egui::Sense::hover());
            paint_turned(
                ui.painter(),
                words,
                rect.center().x,
                rect.top() + 4.0,
                colour,
            );
        }
        // (Not where words are short or left out: a title is as long as
        // it is.)
        PanelModule::Title if !view.title.is_empty() && !upright => {
            // The measuring pass has an intentionally huge UI. The panel
            // group, not that UI, knows what is left between its neighbours.
            let limit = if bar.title_width == 0 {
                ui.ctx().content_rect().width() * 0.4
            } else {
                bar.title_width as f32
            };
            let wide = limit.min(ink.room).min(ui.available_width());
            if wide < 48. {
                return;
            }
            let colour = text.gamma_multiply(if view.focused { 0.95 } else { 0.55 });
            let mut job = egui::text::LayoutJob::simple_singleline(
                view.title.chars().take(200).collect(),
                ink.font(13.),
                colour,
            );
            job.wrap = egui::text::TextWrapping::truncate_at_width(wide);
            let words = ui.painter().layout_job(job);
            let width = if bar.title_width == 0 {
                words.size().x.min(wide)
            } else {
                wide
            };
            let (rect, response) =
                ui.allocate_exact_size(egui::vec2(width, across), egui::Sense::hover());
            if ui.is_rect_visible(rect) {
                let at = egui::pos2(rect.left(), rect.center().y - words.size().y * 0.5);
                if words.elided {
                    response.hint(&view.title);
                }
                ui.painter_at(rect).galley(at, words, colour);
            }
        }
        PanelModule::Clock => {
            let now = jiff::ZonedDateTime::now();
            let format = match bar.clock_format_of(&name) {
                format if format.trim().is_empty() => "%H:%M",
                format => format,
            };
            let said = clock_text(format, &now);
            let month = "A press shows the month.";
            if ink.turned() {
                // One line, turned, as along the top.
                let pressed = cell(
                    ui,
                    ink,
                    &Cell {
                        pressed: true,
                        ..says(Sign::None, Some(said.trim()), text)
                    },
                )
                .hint(month);
                if pressed.clicked() {
                    asked.calendar = Some(pressed.rect);
                }
            } else if upright {
                // Its parts under each other, in their order; the time
                // itself (the part with a colon) larger, its hours over
                // its minutes.
                let parts: Vec<&str> = said.split_whitespace().collect();
                let lines: Vec<(String, f32, egui::Color32)> = parts
                    .iter()
                    .flat_map(|part| {
                        if part.contains(':') {
                            part.split(':')
                                .map(|piece| (piece.to_string(), 14.5, text))
                                .collect::<Vec<_>>()
                        } else {
                            vec![(part.to_string(), 10.5, text.gamma_multiply(0.7))]
                        }
                    })
                    .collect();
                let laid: Vec<_> = lines
                    .into_iter()
                    .map(|(line, size, colour)| {
                        (
                            ui.painter().layout_no_wrap(line, ink.font(size), colour),
                            colour,
                        )
                    })
                    .collect();
                let high: f32 = laid.iter().map(|(line, _)| line.size().y).sum::<f32>() + 8.0;
                let (rect, pressed) =
                    ui.allocate_exact_size(egui::vec2(across, high), egui::Sense::click());
                if pressed.hovered() {
                    ui.painter()
                        .rect_filled(rect, 8.0, text.gamma_multiply(0.10));
                }
                if pressed.hint(month).clicked() {
                    asked.calendar = Some(rect);
                }
                let mut y = rect.top() + 4.0;
                for (line, colour) in laid {
                    let x = rect.center().x - line.size().x / 2.0;
                    let down = line.size().y;
                    ui.painter().galley(egui::pos2(x, y), line, colour);
                    y += down;
                }
            } else {
                let pressed = cell(
                    ui,
                    ink,
                    &Cell {
                        pressed: true,
                        fill: Some(text.gamma_multiply(0.085)),
                        ..says(Sign::None, Some(&said), text)
                    },
                )
                .hint(month);
                if pressed.clicked() {
                    asked.calendar = Some(pressed.rect);
                }
            }
            // Drawn again when the time it shows changes.
            let wait = if format.contains("%S") || format.contains("%T") {
                1000 - u64::from(now.millisecond().unsigned_abs()).min(999)
            } else {
                (60 - u64::from(now.second().unsigned_abs()).min(59)) * 1000
            };
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(wait.max(50)));
        }
        PanelModule::Stats => {
            let windows = view
                .tabs
                .iter()
                .find(|tab| tab.shown)
                .map_or(0, |tab| tab.windows);
            let count = windows.to_string();
            cell(
                ui,
                ink,
                &says(
                    Sign::Font(icons::APP_WINDOW),
                    Some(&count),
                    text.gamma_multiply(0.7),
                ),
            )
            .hint(if windows == 1 {
                "1 window on this workspace".to_string()
            } else {
                format!("{windows} windows on this workspace")
            });
        }
        PanelModule::Notifications => {
            // (The brand has one bell: while nothing is to disturb, it
            // is the icon font's bell with the stroke through it.)
            let (sign, hint) = if shown.quiet {
                (
                    Sign::Font(icons::BELL_SLASH),
                    "Notifications (do not disturb)",
                )
            } else {
                (
                    Sign::Brand(BrandIcon::Notifications, icons::BELL),
                    "Notifications",
                )
            };
            let pressed = cell(
                ui,
                ink,
                &Cell {
                    pressed: true,
                    ..says(sign, None, text)
                },
            );
            if pressed.hint(hint).clicked() {
                asked.pressed = Some(PanelModule::Notifications);
            }
        }
        PanelModule::Power => {
            let pressed = cell(
                ui,
                ink,
                &Cell {
                    pressed: true,
                    fill: Some(text.gamma_multiply(0.075)),
                    ..says(Sign::Brand(BrandIcon::Power, icons::POWER), None, text)
                },
            );
            if pressed.hint("Power").clicked() {
                asked.pressed = Some(PanelModule::Power);
            }
        }
        PanelModule::ControlCentre => {
            let pressed = cell(
                ui,
                ink,
                &Cell {
                    pressed: true,
                    fill: Some(ink.accent.gamma_multiply(0.16)),
                    ..says(Sign::Font(icons::SLIDERS_HORIZONTAL), None, text)
                },
            );
            if pressed.hint("Control centre").clicked() {
                asked.pressed = Some(PanelModule::ControlCentre);
            }
        }
        PanelModule::Tray => {
            let from_right = ui.layout().main_dir() == egui::Direction::RightToLeft;
            draw_tray(ui, shown, ink, asked, from_right);
        }
        PanelModule::Sound => {
            if let Some((percent, muted)) = shown.system.volume {
                // (Upright down a side there is no room for the sign
                // of percent.)
                let said = if ink.short() {
                    percent.to_string()
                } else {
                    format!("{percent}%")
                };
                let colour = if muted { quiet } else { text };
                let hint = if muted {
                    "Sound: muted. A press lets it be heard; the wheel makes it louder and quieter; right-click chooses the device."
                } else {
                    "Sound. A press mutes it; the wheel makes it louder and quieter; right-click chooses the device."
                };
                // (The brand's sign where it has one for how it is: it
                // has none for "muted" and "no sound".)
                let sign = match sound_sign(percent, muted) {
                    Some(sign) => Sign::Brand(sign, sound_icon(percent, muted)),
                    None => Sign::Font(sound_icon(percent, muted)),
                };
                let button = cell(
                    ui,
                    ink,
                    &Cell {
                        pressed: true,
                        ..says(sign, Some(&said), colour)
                    },
                )
                .hint(hint);
                meter(
                    ui,
                    ink,
                    &button,
                    if muted { 0 } else { percent },
                    ink.accent,
                );
                if button.clicked() {
                    asked.sound = Some(SoundAsk::Mute);
                }
                // The other button: which device to play on.
                if button.secondary_clicked() {
                    asked.sound_menu = Some(button.rect);
                }
                if button.contains_pointer() {
                    asked.over_sound = true;
                }
            }
        }
        PanelModule::Brightness => {
            if let Some(percent) = shown.system.brightness {
                let said = if ink.short() {
                    percent.to_string()
                } else {
                    format!("{percent}%")
                };
                let response = cell(ui, ink, &says(Sign::Font(icons::SUN), Some(&said), text))
                    .hint("Brightness. The wheel makes it brighter and darker.");
                meter(
                    ui,
                    ink,
                    &response,
                    percent,
                    egui::Color32::from_rgb(248, 184, 83),
                );
                // (The wheel over it is its own, as over the sound.)
                if response.contains_pointer() {
                    asked.over_brightness = true;
                }
            }
        }
        PanelModule::Battery => {
            if let Some(battery) = shown.system.battery {
                let said = if ink.short() {
                    battery.percent.to_string()
                } else {
                    format!("{}%", battery.percent)
                };
                let low = !battery.charging && battery.percent < 15;
                let colour = if low {
                    egui::Color32::from_rgb(240, 110, 90)
                } else {
                    text
                };
                // (The brand's battery, but while it is charged: for
                // that the pack has no sign.)
                let sign = if battery.charging {
                    Sign::Font(battery_icon(battery))
                } else {
                    Sign::Brand(BrandIcon::Battery, battery_icon(battery))
                };
                let response =
                    cell(ui, ink, &says(sign, Some(&said), colour)).hint(if battery.charging {
                        "Battery, on the mains"
                    } else {
                        "Battery"
                    });
                meter(
                    ui,
                    ink,
                    &response,
                    battery.percent as u32,
                    if low {
                        colour
                    } else {
                        egui::Color32::from_rgb(87, 205, 146)
                    },
                );
            }
        }
        PanelModule::Network => {
            if let Some(network) = &shown.system.network {
                let (icon, hint) = match (network.connected, network.wireless) {
                    (true, true) => (icons::WIFI_HIGH, "Wireless network"),
                    (true, false) => (icons::PLUGS_CONNECTED, "Network by cable"),
                    (false, _) => (icons::WIFI_SLASH, "No network"),
                };
                let colour = if network.connected { text } else { quiet };
                let hint = if network.name.is_empty() {
                    hint.to_string()
                } else {
                    format!("{hint}: {}", network.name)
                };
                // A press opens the control centre, where the network is
                // named with the rest of what is set often.
                // (The brand's sign is the wireless one: a cable and
                // "none" stay the icon font's.)
                let sign = if network.connected && network.wireless {
                    Sign::Brand(BrandIcon::Network, icon)
                } else {
                    Sign::Font(icon)
                };
                let pressed = cell(
                    ui,
                    ink,
                    &Cell {
                        pressed: true,
                        ..says(sign, None, colour)
                    },
                );
                if pressed
                    .hint(format!("{hint}. A press opens the control centre."))
                    .clicked()
                {
                    asked.pressed = Some(PanelModule::Network);
                }
            }
        }
        PanelModule::Taskbar => draw_tasks(ui, shown, ink, asked),
        PanelModule::Keyboard => {
            if let Some(layout) = shown.keyboard {
                // Its short word; the hint has the whole name and what a
                // press does.
                let short = layout.short.to_uppercase();
                let hint = if layout.count > 1 {
                    format!(
                        "Keyboard: {} ({} of {}). A press goes to the next layout.",
                        layout.name,
                        layout.index + 1,
                        layout.count
                    )
                } else {
                    format!(
                        "Keyboard: {}. More layouts are named in the settings (Input).",
                        layout.name
                    )
                };
                let response = cell(
                    ui,
                    ink,
                    &Cell {
                        sign: Sign::None,
                        words: Some(&short),
                        colour: text,
                        fill: Some(text.gamma_multiply(0.07)),
                        pressed: layout.count > 1,
                    },
                )
                .hint(hint);
                if layout.count > 1 {
                    if response.clicked() {
                        asked.keyboard = Some(true);
                    } else if response.secondary_clicked() {
                        asked.keyboard = Some(false);
                    }
                }
            }
        }
        PanelModule::Spacer => {
            ui.add_space(12.0);
        }
        PanelModule::Separator => {
            // A thin line across the panel, shorter than it is thick.
            let (rect, _) = ui.allocate_exact_size(along(7.0), egui::Sense::hover());
            let stroke = egui::Stroke::new(1.0, text.gamma_multiply(0.22));
            let reach = (across * 0.32).max(4.0);
            if upright {
                ui.painter().hline(
                    (rect.center().x - reach)..=(rect.center().x + reach),
                    rect.center().y,
                    stroke,
                );
            } else {
                ui.painter().vline(
                    rect.center().x,
                    (rect.center().y - reach)..=(rect.center().y + reach),
                    stroke,
                );
            }
        }
        PanelModule::Load => {
            if let Some(load) = shown.extras.load {
                // The processor, and how full the memory is. (Upright and
                // short: the processor alone.)
                let said = if ink.short() {
                    load.processor.to_string()
                } else {
                    format!("{}%  {}%", load.processor, load.memory)
                };
                let colour = if load.processor >= 90 || load.memory >= 90 {
                    egui::Color32::from_rgb(240, 110, 90)
                } else {
                    text.gamma_multiply(0.8)
                };
                cell(ui, ink, &says(Sign::Font(icons::CPU), Some(&said), colour)).hint(format!(
                    "The processor is {} % busy; the memory is {} % full.",
                    load.processor, load.memory
                ));
            }
        }
        PanelModule::Gpu => {
            if let Some(gpu) = shown.extras.gpu {
                // How busy the card is, and how full its memory. (Upright
                // and short: how busy alone.)
                let said = match gpu.memory {
                    _ if ink.short() => gpu.busy.to_string(),
                    Some(memory) => format!("{}%  {memory}%", gpu.busy),
                    None => format!("{}%", gpu.busy),
                };
                let hot = gpu.busy >= 90
                    || gpu.memory.is_some_and(|memory| memory >= 90)
                    || gpu.temperature.is_some_and(|degrees| degrees >= 85);
                let colour = if hot {
                    egui::Color32::from_rgb(240, 110, 90)
                } else {
                    text.gamma_multiply(0.8)
                };
                let mut hint = format!("The graphics card is {} % busy", gpu.busy);
                if let Some(memory) = gpu.memory {
                    hint.push_str(&format!("; its memory is {memory} % full"));
                }
                if let Some(degrees) = gpu.temperature {
                    hint.push_str(&format!("; it is {degrees} °C"));
                }
                hint.push('.');
                cell(
                    ui,
                    ink,
                    &says(Sign::Font(icons::GRAPHICS_CARD), Some(&said), colour),
                )
                .hint(hint);
            }
        }
        PanelModule::Map => {
            let Some(map) = &view.map else {
                return;
            };
            let size = map.size(across_of(ui, ink.upright) - 4.0, ink.upright);
            let (room, response) = ui.allocate_exact_size(size, egui::Sense::click());
            let painter = ui.painter();
            let under = response.hover_pos().and_then(|at| map.at(at, room));
            let focused = view.tasks.iter().find(|task| task.focused);
            for place in &map.windows {
                let colour = if focused.is_some_and(|task| task.id == place.window) {
                    ink.accent
                } else {
                    text.gamma_multiply(if under == Some(place.window) {
                        0.7
                    } else {
                        0.35
                    })
                };
                // (A hair between two that stand side by side.)
                painter.rect_filled(map.on_map(place, room).shrink(0.75), 1.5, colour);
            }
            painter.rect_stroke(
                map.on_map(&map.view, room),
                2.0,
                egui::Stroke::new(1.0, text.gamma_multiply(0.9)),
                egui::StrokeKind::Inside,
            );
            let named = under
                .and_then(|window| view.tasks.iter().find(|task| task.id == window))
                .map(|task| task.title.clone());
            let response = response
                .hint(named.unwrap_or_else(|| "The space, and the part of it in view".to_string()));
            if response.clicked() {
                asked.go = under;
            }
        }
        PanelModule::RemoteWindows => {
            let count = shown.extras.remote;
            let said = count.to_string();
            let hint = match count {
                0 => "Windows of other machines".to_string(),
                1 => "One window of another machine is shown here".to_string(),
                _ => format!("{count} windows of other machines are shown here"),
            };
            let button = cell(
                ui,
                ink,
                &Cell {
                    pressed: true,
                    ..says(
                        Sign::Font(icons::SCREENCAST),
                        (count > 0).then_some(said.as_str()),
                        if count > 0 { ink.accent } else { text },
                    )
                },
            )
            .hint(format!("{hint}. A press lists them."));
            if button.clicked() {
                asked.remote_menu = Some(button.rect);
            }
        }
        PanelModule::Programs => {
            let face = crate::programs::face(&shown.extras.programs, ink.short());
            if let Some((sign, said, colour, hint)) = face {
                let button = cell(
                    ui,
                    ink,
                    &Cell {
                        pressed: true,
                        ..says(Sign::Font(sign), Some(&said), colour.unwrap_or(text))
                    },
                )
                .hint(hint);
                if button.clicked() {
                    asked.programs_menu = Some(button.rect);
                }
            }
        }
        PanelModule::Media => {
            if let Some((line, playing)) = &shown.extras.playing {
                // What is on, cut to what a panel has room for; a press
                // pauses it or lets it go on, the other button is the
                // next piece.
                let most = if upright { 28 } else { 36 };
                let said = media_words(line, most);
                let button = cell(
                    ui,
                    ink,
                    &Cell {
                        sign: Sign::Font(if *playing { icons::PAUSE } else { icons::PLAY }),
                        words: (!ink.short()).then_some(said.as_str()),
                        colour: if *playing { text } else { quiet },
                        fill: None,
                        pressed: true,
                    },
                )
                .hint(format!(
                    "{line}. A press {}; right-click is the next piece.",
                    if *playing {
                        "pauses it"
                    } else {
                        "lets it go on"
                    }
                ));
                if button.clicked() {
                    asked.media = Some(MediaAsk::PlayPause);
                }
                if button.secondary_clicked() {
                    asked.media = Some(MediaAsk::Next);
                }
            }
        }
        PanelModule::Custom => {
            // What its program wrote, else its own words; nothing where
            // there is neither.
            let custom = bar.custom_of(&name);
            let wrote = shown.extras.custom.get(&name);
            let said = wrote
                .map_or(custom.text.as_str(), |wrote| wrote.text.as_str())
                .trim();
            if !said.is_empty() {
                let starts = !custom.on_press.is_empty() || custom.live && wrote.is_some();
                let colour = wrote.and_then(|wrote| wrote.colour);
                let colour = colour.map_or(text, |[red, green, blue]| {
                    egui::Color32::from_rgb(red, green, blue)
                });
                let mut button = cell(
                    ui,
                    ink,
                    &Cell {
                        pressed: starts,
                        ..says(Sign::None, Some(said), colour)
                    },
                );
                if let Some(wrote) = wrote.filter(|wrote| !wrote.hint.is_empty()) {
                    button = button.hint(wrote.hint.as_str());
                }
                if starts && button.clicked() {
                    asked.custom_pressed = Some(name.clone());
                }
                if starts && custom.live && button.secondary_clicked() {
                    asked.custom_second = Some(name.clone());
                }
            }
        }
        // Nothing to show now, or not known to this version.
        PanelModule::Layout | PanelModule::Title | PanelModule::Other(_) => {}
    }
}

/// What is playing, as a panel writes it: on one line, whatever breaks
/// the player put in the piece's name (a video's, a post's), and of
/// `most` letters at the most, the last an "…" where it was longer.
fn media_words(line: &str, most: usize) -> String {
    let flat = line.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= most {
        return flat;
    }
    let kept: String = flat.chars().take(most.saturating_sub(1)).collect();
    format!("{}…", kept.trim_end())
}

/// A button of the taskbar is not shorter than this along the panel: a
/// window's picture, or a letter of its name.
pub const TASK_LEAST: f32 = 28.0;

/// A button narrower than this has no room for words beside its picture:
/// the picture alone. (One without a picture: a letter of its name.)
const TASK_WORDS: f32 = 72.0;
const TASK_WORDS_ALONE: f32 = 48.0;

/// How long the button is that stands for the windows there is no room
/// for.
pub const TASK_MORE: f32 = 30.0;

/// Where the taskbar notes how long it came to be in this frame, for the
/// group it stands in.
fn task_long_id() -> egui::Id {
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
fn task_program(task: &Task) -> Option<&str> {
    [task.icon.as_str(), task.class.as_str()]
        .into_iter()
        .map(str::trim)
        .find(|said| !said.is_empty())
}

/// How long the thin line between pins is along the panel.
const TASK_LINE_LONG: f32 = 9.0;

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
fn grouped<'a>(tasks: impl IntoIterator<Item = &'a Task>, together: bool) -> Vec<Vec<&'a Task>> {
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
fn mixed<'a>(pinned: Vec<Slot<'a>>, loose: Vec<Slot<'a>>, order: &[String]) -> Vec<Slot<'a>> {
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
const MINIMIZED_INK: f32 = 0.7;

/// How a window's button in the taskbar is drawn.
#[derive(Debug, Clone, Copy, PartialEq)]
struct TaskLook {
    fill: egui::Color32,
    /// The line around it, where it has one.
    outline: Option<egui::Color32>,
    /// The accent's line at its edge: it has the keyboard.
    keys_line: bool,
    /// What its picture is drawn through (white: as it is).
    picture: egui::Color32,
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
fn task_look(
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
const BOUNCE_TIME: f32 = 1.2;
const BOUNCE_HEIGHT: f32 = 6.0;
/// The pill under the button whose window is in use: how long, and how
/// long it takes to slide to another; and how far apart the dots for a
/// button's windows are.
const PILL_LONG: f32 = 18.0;
const PILL_TIME: f32 = 0.18;
const DOT_APART: f32 = 5.5;
/// The colours of a progress that is paused, of one that failed, of a
/// count, and of the glow of a button that asks for attention.
const PAUSED: egui::Color32 = egui::Color32::from_rgb(232, 172, 44);
const FAILED: egui::Color32 = egui::Color32::from_rgb(226, 72, 72);
const COUNT: egui::Color32 = egui::Color32::from_rgb(214, 58, 64);
const ATTENTION: egui::Color32 = egui::Color32::from_rgb(255, 168, 64);

/// A place on its way from one to another (`part` from 0 to 1).
fn between(from: egui::Rect, to: egui::Rect, part: f32) -> egui::Rect {
    egui::Rect::from_min_max(from.min.lerp(to.min, part), from.max.lerp(to.max, part))
}

/// How long buttons take to grow when the pointer comes, or to shrink
/// back when it goes, in seconds.
const MAGNIFY_TIME: f32 = 0.14;

/// How far from the pointer magnification reaches, in buttons.
const MAGNIFY_REACH: f32 = 2.5;

/// How a button whose middle is this far along the taskbar from the
/// pointer, and this long, is moved aside and how much larger it is,
/// where the bar grows by `much` (1: twice as large) under the pointer
/// and not at all `reach` away. The bar is stretched as a bell under the
/// pointer, which stays where it is; a button takes what its own stretch
/// of the bar became, so that buttons lie side by side still.
fn magnified_at(from: f32, long: f32, reach: f32, much: f32) -> (f32, f32) {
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
fn draw_extra(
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
fn overlay_texture(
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

/// The command that gives a window the keyboard. One the person minimized
/// is brought back by it first, to its own workspace, on its display (the
/// window manager does that for a window it is asked to focus).
pub fn go_to_window(id: u64) -> String {
    serde_json::json!({"command": "focus_window", "selector": {"kind": "handle", "value": id}})
        .to_string()
}

/// The same, by the process a window is of.
pub fn go_to_window_of(process: u32) -> String {
    serde_json::json!({"command": "focus_window",
        "selector": {"kind": "process_id", "value": process}})
    .to_string()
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

/// The command that closes a window (the middle button on its button of
/// the taskbar).
pub fn close_window(id: u64) -> String {
    serde_json::json!({"command": "close_window", "selector": {"kind": "handle", "value": id}})
        .to_string()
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
fn draw_tasks(ui: &mut egui::Ui, shown: &Shown, ink: &Ink, asked: &mut Asked) {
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
const TASK_SLIDE: f32 = 0.2;
const TASK_GROW: f32 = 0.22;
/// How long the puff of a pin that is taken off lasts.
const PUFF_TIME: f32 = 0.42;

/// Fast at first, slow at the end.
fn ease(part: f32) -> f32 {
    let part = part.clamp(0.0, 1.0);
    1.0 - (1.0 - part).powi(3)
}

/// A value on its way from one to another, from a moment on.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Tween {
    from: f32,
    to: f32,
    since: f64,
}

impl Tween {
    fn at(value: f32) -> Tween {
        Tween {
            from: value,
            to: value,
            since: 0.0,
        }
    }

    fn value(&self, now: f64, time: f32) -> f32 {
        if time <= 0.0 {
            return self.to;
        }
        let part = ((now - self.since) / time as f64) as f32;
        self.from + (self.to - self.from) * ease(part)
    }

    fn moving(&self, now: f64, time: f32) -> bool {
        self.from != self.to && now - self.since < time as f64
    }

    /// On its way to another value from where it is now.
    fn toward(&mut self, to: f32, now: f64, time: f32) {
        if (to - self.to).abs() > 0.01 {
            self.from = self.value(now, time);
            self.to = to;
            self.since = now;
        }
    }
}

/// What the taskbar keeps of its buttons from frame to frame.
#[derive(Debug, Clone, Default)]
struct Motion {
    /// Where each was drawn (from where the taskbar begins), and on its
    /// way to.
    places: std::collections::HashMap<String, Tween>,
    /// Where each stood in the last frame.
    homes: std::collections::HashMap<String, egui::Rect>,
    /// When those that came came.
    born: std::collections::HashMap<String, f64>,
    /// The block that is taken and carried.
    lifted: Option<Lifted>,
    /// Where pins were taken off, and when.
    puffs: Vec<(egui::Pos2, f64)>,
    /// Where the pointer was in the last frame.
    pointer: Option<egui::Pos2>,
    /// The button the keyboard is on (by its number), while the taskbar
    /// has it; and whether the panel had the keyboard in the last frame.
    selected: Option<usize>,
    had_keyboard: bool,
    /// A frame was drawn before (the first draws nothing growing).
    seen: bool,
    /// The buttons that ask for attention (by their keys), and since
    /// when: they bounce when they begin.
    urgent: std::collections::HashMap<String, f64>,
    /// The pill under the button whose window is in use: from where, to
    /// where, since when.
    pill: Option<(egui::Rect, egui::Rect, f64)>,
    /// Where along the taskbar the pointer was last over it, for the
    /// buttons that grow under it to shrink back around that place.
    magnified_at: Option<f32>,
}

#[derive(Debug, Clone)]
struct Lifted {
    /// Its block's key.
    key: String,
    /// The button that was taken.
    grabbed: egui::Id,
    /// How far along the block from its start it was taken.
    grab: f32,
}

/// Buttons that go together: a pinned program's windows with a button
/// each; else one button.
#[derive(Debug, Clone)]
struct Block {
    key: String,
    first: usize,
    last: usize,
    pinned: bool,
    line: bool,
    parting: bool,
}

/// What stands along the taskbar, in its order: a block, or the place
/// that opens for something dragged over the panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Spot {
    Block(usize),
    Phantom,
}

/// How many windows the list of them shows at once (more are scrolled).
const TASK_LINES: usize = 12;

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
const WINDOW_PICTURE: egui::Vec2 = egui::vec2(208.0, 130.0);
const WINDOW_PICTURES_ROW: usize = 4;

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
    let file = program_file(exe);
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
fn jump_lines(jump: &Jump) -> Vec<TaskLine> {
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
fn quick_link_sign(key: &str) -> &'static str {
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

/// How large the month's calendar under a panel's clock is, in points.
pub fn calendar_size() -> egui::Vec2 {
    egui::vec2(268.0, 262.0)
}

/// The days of a month as a calendar lays them out: weeks from Monday
/// to Sunday, each place a day of the month or nothing.
pub fn month_grid(year: i16, month: i8) -> Vec<[Option<i8>; 7]> {
    let Ok(first) = jiff::civil::Date::new(year, month, 1) else {
        return Vec::new();
    };
    let lead = first.weekday().to_monday_zero_offset() as usize;
    let days = first.days_in_month() as usize;
    let mut weeks = Vec::new();
    let mut week = [None; 7];
    for day in 0..days {
        let place = (lead + day) % 7;
        week[place] = Some(day as i8 + 1);
        if place == 6 || day + 1 == days {
            weeks.push(week);
            week = [None; 7];
        }
    }
    weeks
}

/// The month before or after one (`by`: -1 or 1).
pub fn month_by(year: i16, month: i8, by: i8) -> (i16, i8) {
    let months = i32::from(year) * 12 + i32::from(month) - 1 + i32::from(by);
    (
        months.div_euclid(12) as i16,
        months.rem_euclid(12) as i8 + 1,
    )
}

/// The calendar under a panel's clock: the month `shown` (a year and a
/// month, which its arrows change), a week in a row from Monday on,
/// today marked. It is to be looked at: nothing in it is chosen.
pub fn calendar(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    today: jiff::civil::Date,
    shown: &mut (i16, i8),
) {
    const MONTHS: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    egui::CentralPanel::default()
        .frame(
            egui::Frame::new()
                .fill(palette.surface)
                .inner_margin(egui::Margin::same(10)),
        )
        .show(ui, |ui| {
            let (year, month) = *shown;
            let wide = ui.available_width();
            // The month and its year, with an arrow at each side; a
            // press on the name is back at today's.
            let (line, _) = ui.allocate_exact_size(egui::vec2(wide, 28.0), egui::Sense::hover());
            let arrow = |ui: &mut egui::Ui, at: egui::Rect, sign: &str| -> bool {
                let response = ui.interact(at, ui.scope_id().with(sign), egui::Sense::click());
                if response.hovered() {
                    ui.painter()
                        .rect_filled(at, 6, palette.text.gamma_multiply(0.10));
                }
                ui.painter().text(
                    at.center(),
                    egui::Align2::CENTER_CENTER,
                    sign,
                    egui::FontId::proportional(14.0),
                    palette.text,
                );
                response.clicked()
            };
            let side = egui::vec2(28.0, 28.0);
            if arrow(
                ui,
                egui::Rect::from_min_size(line.min, side),
                icons::CARET_LEFT,
            ) {
                *shown = month_by(year, month, -1);
            }
            if arrow(
                ui,
                egui::Rect::from_min_size(egui::pos2(line.right() - 28.0, line.top()), side),
                icons::CARET_RIGHT,
            ) {
                *shown = month_by(year, month, 1);
            }
            let name = egui::Rect::from_min_max(
                egui::pos2(line.left() + 32.0, line.top()),
                egui::pos2(line.right() - 32.0, line.bottom()),
            );
            let back = ui.interact(name, ui.scope_id().with("month"), egui::Sense::click());
            if back.clicked() {
                *shown = (today.year(), today.month());
            }
            ui.painter().text(
                name.center(),
                egui::Align2::CENTER_CENTER,
                format!("{} {year}", MONTHS[(month.clamp(1, 12) - 1) as usize]),
                egui::FontId::proportional(14.0),
                palette.text,
            );
            ui.add_space(4.0);
            let cell = egui::vec2(wide / 7.0, 28.0);
            // The days of the week, Monday first.
            let (row, _) = ui.allocate_exact_size(egui::vec2(wide, 22.0), egui::Sense::hover());
            for (place, day) in ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"]
                .iter()
                .enumerate()
            {
                ui.painter().text(
                    egui::pos2(row.left() + cell.x * (place as f32 + 0.5), row.center().y),
                    egui::Align2::CENTER_CENTER,
                    *day,
                    egui::FontId::proportional(11.5),
                    palette.muted,
                );
            }
            for week in month_grid(year, month) {
                let (row, _) =
                    ui.allocate_exact_size(egui::vec2(wide, cell.y), egui::Sense::hover());
                for (place, day) in week.iter().enumerate() {
                    let Some(day) = day else {
                        continue;
                    };
                    let centre =
                        egui::pos2(row.left() + cell.x * (place as f32 + 0.5), row.center().y);
                    let is_today =
                        (today.year(), today.month(), today.day()) == (year, month, *day);
                    if is_today {
                        ui.painter().circle_filled(centre, 12.0, palette.accent);
                    }
                    ui.painter().text(
                        centre,
                        egui::Align2::CENTER_CENTER,
                        day.to_string(),
                        egui::FontId::proportional(13.0),
                        if is_today {
                            theme::readable(egui::Color32::BLACK, palette.accent, 4.5)
                        } else if place >= 5 {
                            palette.muted
                        } else {
                            palette.text
                        },
                    );
                }
            }
        });
}

/// What a panel's own menu can be asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PanelAsk {
    /// Open the settings at the panels.
    Settings,
    /// Another panel, made as this model.
    Add(gevrek_model::settings::PanelModel),
    /// This panel at another edge of its displays.
    Move(PanelEdge),
    /// This panel out of sight until the pointer comes to its edge, or
    /// always there.
    Hide(bool),
    /// This panel taken away.
    Remove,
    /// What stands on this panel placed by taking and putting down, on
    /// the panel itself; or done with that.
    Arrange(bool),
}

/// The lines of a panel's own menu, in their order: what each asks, its
/// sign and its words, and whether it is on already (marked, and not
/// to be chosen again).
fn panel_lines(
    bar: &PanelProfile,
    panels: usize,
    arranging: bool,
) -> Vec<(PanelAsk, &'static str, String, bool)> {
    use gevrek_model::settings::{PanelHide, PanelModel};
    let mut lines = vec![
        (
            PanelAsk::Settings,
            icons::SLIDERS_HORIZONTAL,
            "Panel settings".to_string(),
            false,
        ),
        (
            PanelAsk::Arrange(!arranging),
            icons::HAND_GRABBING,
            "Move what stands on it".to_string(),
            arranging,
        ),
    ];
    for (edge, sign, words) in [
        (PanelEdge::Top, icons::ARROW_UP, "Move to the top"),
        (PanelEdge::Bottom, icons::ARROW_DOWN, "Move to the bottom"),
        (PanelEdge::Left, icons::ARROW_LEFT, "Move to the left side"),
        (
            PanelEdge::Right,
            icons::ARROW_RIGHT,
            "Move to the right side",
        ),
    ] {
        lines.push((
            PanelAsk::Move(edge),
            sign,
            words.to_string(),
            bar.edge == edge,
        ));
    }
    let hidden = bar.hide == PanelHide::Always;
    lines.push((
        PanelAsk::Hide(!hidden),
        icons::EYE_SLASH,
        "Hide until the pointer comes to its edge".to_string(),
        hidden,
    ));
    for model in PanelModel::ALL {
        lines.push((
            PanelAsk::Add(model),
            icons::PLUS,
            format!("Add: {}", model.label().to_lowercase()),
            false,
        ));
    }
    lines.push((
        PanelAsk::Remove,
        icons::TRASH,
        if panels > 1 {
            "Remove this panel".to_string()
        } else {
            "Remove this panel (the only one)".to_string()
        },
        false,
    ));
    lines
}

/// How large a panel's own menu is, in points.
pub fn panel_menu_size(bar: &PanelProfile, panels: usize) -> egui::Vec2 {
    egui::vec2(
        340.0,
        12.0 + (TRAY_LINE + 2.0) * panel_lines(bar, panels, false).len() as f32,
    )
}

/// A panel's own menu (the other button on the panel, where nothing
/// stands): its settings, another edge, out of sight or not, a panel
/// more, and this one taken away. `panels`: how many there are. What was
/// chosen, if anything was.
pub fn panel_menu(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    bar: &PanelProfile,
    panels: usize,
    arranging: bool,
) -> Option<PanelAsk> {
    let mut chosen = None;
    egui::CentralPanel::default()
        .frame(
            egui::Frame::new()
                .fill(palette.surface)
                .inner_margin(egui::Margin::same(6)),
        )
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            let lines = panel_lines(bar, panels, arranging);
            // (The edge it is at is read, not pressed.)
            let live = |index: usize| !matches!(lines[index], (PanelAsk::Move(_), _, _, true));
            let (on, chose) = menu_keys(ui.ctx(), lines.len(), live, false);
            let font = egui::FontId::proportional(13.0);
            for (index, (ask, sign, words, marked)) in lines.iter().enumerate() {
                let live = live(index);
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
                if *marked {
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
                    *sign,
                    font.clone(),
                    ink,
                );
                ui.painter().text(
                    egui::pos2(line.left() + 56.0, line.center().y),
                    egui::Align2::LEFT_CENTER,
                    words,
                    font.clone(),
                    ink,
                );
                if live && (response.clicked() || (chose && on == Some(index))) {
                    chosen = Some(*ask);
                }
            }
        });
    chosen
}

/// Carry out what a panel's own menu was asked, on a configuration:
/// whether it is another configuration now. (`Settings` changes none: it
/// opens the settings.)
pub fn panel_asked(config: &mut gevrek_model::config::Config, panel: &str, ask: PanelAsk) -> bool {
    use gevrek_model::settings::PanelHide;
    let shell = &mut config.desktop.shell;
    match ask {
        // (Neither is the configuration's: one opens the settings, the
        // other is how the panel is drawn for a while.)
        PanelAsk::Settings | PanelAsk::Arrange(_) => false,
        PanelAsk::Add(model) => {
            shell.add_panel(model.panel());
            true
        }
        PanelAsk::Remove => shell.remove_panel(panel),
        PanelAsk::Move(edge) => match shell.panel_of_mut(panel) {
            Some(own) if own.edge != edge => {
                own.edge = edge;
                true
            }
            _ => false,
        },
        PanelAsk::Hide(hide) => match shell.panel_of_mut(panel) {
            Some(own) => {
                let wanted = if hide {
                    PanelHide::Always
                } else {
                    PanelHide::Never
                };
                let other = own.hide != wanted;
                own.hide = wanted;
                other
            }
            None => false,
        },
    }
}

/// How large the menu of devices to play on is, in points.
pub fn sound_menu_size(outputs: usize) -> egui::Vec2 {
    egui::vec2(380.0, 14.0 + 32.0 * outputs.max(1) as f32)
}

/// The menu under a panel's sound: the devices to play on, the one in
/// use marked. The one that was pressed, if one was.
pub fn sound_menu(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    outputs: &[gevrek_system::sound::Output],
) -> Option<u32> {
    let mut chosen = None;
    egui::CentralPanel::default()
        .frame(
            egui::Frame::new()
                .fill(palette.surface)
                .inner_margin(egui::Margin::same(6)),
        )
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            if outputs.is_empty() {
                ui.label(
                    egui::RichText::new("No device to play on is known.").color(palette.muted),
                );
            }
            let (on, chose) = menu_keys(ui.ctx(), outputs.len(), |_| true, false);
            for (index, output) in outputs.iter().enumerate() {
                let name: String = output.name.chars().take(48).collect();
                let label = egui::RichText::new(name).size(13.0);
                let button = egui::Button::selectable(output.chosen, label)
                    .min_size(egui::vec2(ui.available_width(), 28.0));
                let response = ui.add(button);
                if on == Some(index) {
                    menu_mark(ui, response.rect, palette);
                }
                if (response.clicked() || (chose && on == Some(index))) && !output.chosen {
                    chosen = Some(output.id);
                }
            }
        });
    chosen
}

/// How large the list of notices is, in points: wide enough to read a
/// sentence in, and as high as what there is to read asks for, roughly
/// (it is scrolled when that was too little).
pub fn notices_size(notices: &[Notice]) -> egui::Vec2 {
    const WIDTH: f32 = 420.0;
    // About sixty letters to a line of this width.
    let lines: usize = notices
        .iter()
        .map(|notice| 1 + notice.text.chars().count().div_ceil(60).max(1))
        .sum();
    egui::vec2(
        WIDTH,
        (20.0 + 19.0 * lines as f32 + 10.0 * notices.len() as f32).clamp(60.0, 420.0),
    )
}

/// What a line of the privacy menu asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrivacyAsk {
    /// Mute the microphone in use, or let it be heard again.
    ToggleMicrophone,
    /// End gevrek's own sharing of the screen.
    EndSharing,
    /// Show something else in gevrek's own sharing.
    ShareOther,
}

/// How large the privacy menu is for who uses what.
pub fn privacy_menu_size(in_use: &gevrek_system::privacy::InUse) -> egui::Vec2 {
    let kinds = [&in_use.microphone, &in_use.camera, &in_use.screen];
    let lines: usize = kinds.iter().map(|names| names.len()).sum();
    let headings = kinds.iter().filter(|names| !names.is_empty()).count();
    let buttons = usize::from(!in_use.microphone.is_empty())
        + 2 * usize::from(in_use.screen.iter().any(|name| name == SHARED_BY_GEVREK));
    egui::vec2(
        300.0,
        (24.0 + 24.0 * headings as f32 + 20.0 * lines as f32 + 34.0 * buttons as f32)
            .clamp(60.0, 420.0),
    )
}

/// The privacy menu: who uses the microphone, the camera and the screen,
/// with the microphone's mute (`muted`: it is muted now) and an end to
/// gevrek's own sharing. What was pressed.
pub fn privacy_menu(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    mark: &gevrek_model::settings::PrivacyMark,
    in_use: &gevrek_system::privacy::InUse,
    muted: bool,
) -> Option<PrivacyAsk> {
    let rgb = |(red, green, blue): (u8, u8, u8)| egui::Color32::from_rgb(red, green, blue);
    let mut asked = None;
    egui::CentralPanel::default()
        .frame(
            egui::Frame::new()
                .fill(palette.surface)
                .inner_margin(egui::Margin::same(10)),
        )
        .show(ui, |ui| {
            if in_use.is_empty() {
                ui.label(egui::RichText::new("Nothing is in use.").color(palette.muted));
            }
            for (sign, colour, what, names) in [
                (
                    icons::MICROPHONE,
                    mark.microphone_colour,
                    "Microphone",
                    &in_use.microphone,
                ),
                (
                    icons::VIDEO_CAMERA,
                    mark.camera_colour,
                    "Camera",
                    &in_use.camera,
                ),
                (
                    icons::SCREENCAST,
                    mark.screen_colour,
                    "Screen",
                    &in_use.screen,
                ),
            ] {
                if names.is_empty() {
                    continue;
                }
                ui.label(
                    egui::RichText::new(format!("{sign}  {what}"))
                        .size(13.5)
                        .strong()
                        .color(rgb(colour)),
                );
                for name in names {
                    ui.label(egui::RichText::new(name).size(13.0).color(palette.text));
                }
                if what == "Microphone" {
                    let words = if muted {
                        "Let the microphone be heard"
                    } else {
                        "Mute the microphone"
                    };
                    if ui.button(words).clicked() {
                        asked = Some(PrivacyAsk::ToggleMicrophone);
                    }
                }
                if what == "Screen" && names.iter().any(|name| name == SHARED_BY_GEVREK) {
                    if ui.button("Show something else").clicked() {
                        asked = Some(PrivacyAsk::ShareOther);
                    }
                    if ui.button("End the sharing").clicked() {
                        asked = Some(PrivacyAsk::EndSharing);
                    }
                }
                ui.add_space(6.0);
            }
        });
    asked
}

/// What the window manager has to tell, in full.
pub fn notices_list(ui: &mut egui::Ui, palette: &theme::Palette, notices: &[Notice]) {
    egui::CentralPanel::default()
        .frame(
            egui::Frame::new()
                .fill(palette.surface)
                .inner_margin(egui::Margin::same(10)),
        )
        .show(ui, |ui| {
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    if notices.is_empty() {
                        ui.label(egui::RichText::new("Nothing to tell.").color(palette.muted));
                    }
                    for notice in notices {
                        ui.label(
                            egui::RichText::new(&notice.title)
                                .size(13.5)
                                .strong()
                                .color(palette.text),
                        );
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(&notice.text)
                                    .size(13.0)
                                    .color(palette.muted),
                            )
                            .wrap(),
                        );
                        ui.add_space(8.0);
                    }
                });
        });
}

/// The time as a format of the `strftime` kind writes it. A format that
/// is not one shows as it is written.
fn clock_text(format: &str, now: &jiff::ZonedDateTime) -> String {
    // The signs that stand for several others are written out, as the
    // clock has always written them.
    let mut whole = String::with_capacity(format.len());
    let mut signs = format.chars();
    while let Some(sign) = signs.next() {
        if sign != '%' {
            whole.push(sign);
            continue;
        }
        match signs.next() {
            Some('c') => whole.push_str("%a %b %e %H:%M:%S %Y"),
            Some('x') => whole.push_str("%m/%d/%y"),
            Some('X') => whole.push_str("%H:%M:%S"),
            Some('v') => whole.push_str("%e-%b-%Y"),
            Some('+') => whole.push_str("%Y-%m-%dT%H:%M:%S%:z"),
            Some('Z') => whole.push_str("%:z"),
            Some(other) => {
                whole.push('%');
                whole.push(other);
            }
            None => whole.push('%'),
        }
    }
    let mut said = String::new();
    if std::fmt::Write::write_fmt(&mut said, format_args!("{}", now.strftime(&whole))).is_err() {
        said = format.to_string();
    }
    said
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A hint that could not be shown yet opens at the next step that
    /// still wants it, at once; another thing's hint waits as ever.
    #[test]
    fn a_hint_not_shown_yet_opens_when_asked_again() {
        let now = std::time::Instant::now();
        let mut hints: Hints<u32> = Hints::default();
        assert!(matches!(hints.step(Some("Mail"), now), HintStep::Wait(_)));
        let later = now + HINT_AFTER;
        assert_eq!(hints.step(Some("Mail"), later), HintStep::Open(None));
        hints.not_yet("Mail", later);
        assert_eq!(hints.step(Some("Mail"), later), HintStep::Open(None));
        hints.not_yet("Mail", later);
        assert!(matches!(
            hints.step(Some("Notes"), later),
            HintStep::Wait(_)
        ));
    }

    /// Two displays side by side, each with a panel at the top; the right
    /// one has the keyboard.
    fn two_rooms() -> Vec<Room> {
        vec![
            Room {
                work: (0, 32, 1920, 1048),
                bars: vec![(0, 0, 1920, 32)],
                scale: 1.0,
                focused: false,
                name: String::new(),
            },
            Room {
                work: (1920, 40, 2560, 1400),
                bars: vec![(1920, 0, 2560, 40)],
                scale: 1.25,
                focused: true,
                name: String::new(),
            },
        ]
    }

    /// What is pressed on a panel opens on that panel's display, not on
    /// the one whose workspace has the keyboard.
    #[test]
    fn what_a_panel_asks_for_opens_on_its_own_display() {
        let rooms = two_rooms();
        let left = room_on(&rooms, On::Panel((0, 0, 1920, 32))).expect("a room");
        assert_eq!(left.work, (0, 32, 1920, 1048));
        let right = room_on(&rooms, On::Panel((1920, 0, 2560, 40))).expect("a room");
        assert_eq!(right.work, (1920, 40, 2560, 1400));
        // A key: the display with the keyboard.
        let keys = room_on(&rooms, On::Keyboard).expect("a room");
        assert!(keys.focused);
    }

    /// A panel whose rectangle the state no longer gives as it was (it
    /// floats off the edge, or was moved since) is still on the display
    /// its middle is on, or the nearest.
    #[test]
    fn a_panel_not_among_the_rooms_is_on_the_display_it_is_over() {
        let rooms = two_rooms();
        let floating = room_on(&rooms, On::Panel((100, 4, 800, 28))).expect("a room");
        assert_eq!(floating.work.0, 0);
        let above_right = room_on(&rooms, On::Panel((3000, -50, 400, 30))).expect("a room");
        assert_eq!(above_right.work.0, 1920);
        assert!(room_on(&[], On::Panel((0, 0, 10, 10))).is_none());
        assert!(room_on(&[], On::Keyboard).is_none());
    }

    /// What a person wrote as the clock's format reads as it did.
    #[test]
    fn the_clock_writes_the_time_as_its_format_says() {
        let now = jiff::civil::date(2026, 11, 18)
            .at(9, 5, 7, 0)
            .in_tz("UTC")
            .expect("a time");
        for (format, said) in [
            ("%a %d %b  %H:%M", "Wed 18 Nov  09:05"),
            ("%H:%M", "09:05"),
            ("%H:%M:%S", "09:05:07"),
            ("%T", "09:05:07"),
            ("%R", "09:05"),
            ("%I:%M %p", "09:05 AM"),
            ("%l:%M %P", " 9:05 am"),
            ("%-H.%M", "9.05"),
            ("%A, %-d %B %Y", "Wednesday, 18 November 2026"),
            ("%e %h %y", "18 Nov 26"),
            ("%F", "2026-11-18"),
            ("%D", "11/18/26"),
            ("%d.%m.%Y", "18.11.2026"),
            ("%j", "322"),
            ("%u %w", "3 3"),
            ("%c", "Wed Nov 18 09:05:07 2026"),
            ("%x", "11/18/26"),
            ("%X", "09:05:07"),
            ("%s", "1794992707"),
            ("%v", "18-Nov-2026"),
            ("%+", "2026-11-18T09:05:07+00:00"),
            ("%Z", "+00:00"),
            ("%H:%M:%S%.3f", "09:05:07.000"),
            ("%U %W %V %G %C", "46 46 47 2026 20"),
            ("%%c", "%c"),
            ("%z", "+0000"),
            ("%:z", "+00:00"),
            ("100%%", "100%"),
            ("now", "now"),
            // What is no format shows as it is written.
            ("%!", "%!"),
        ] {
            assert_eq!(clock_text(format, &now), said, "{format}");
        }
    }

    #[test]
    fn the_taskbar_has_the_windows_of_the_shown_workspace() {
        let window = |id: u64, title: &str, focused: bool| serde_json::json!({"window_id": id, "title": title, "class": "app", "is_focused": focused});
        let monitor = serde_json::json!({
            "is_focused": true, "workspace": {"id": 2}, "workspaces": [
                {"id": 1, "name": "1", "detailed_windows": [window(9, "elsewhere", true)]},
                {"id": 2, "name": "2", "detailed_windows": [
                    window(1, "editor", false),
                    window(2, "", true),
                    {"window_id": 3, "title": "border", "is_border_window": true},
                ]},
            ]
        });
        let view = view_of(&monitor);
        let ids: Vec<u64> = view.tasks.iter().map(|task| task.id).collect();
        assert_eq!(ids, [1, 2]);
        assert!(view.tasks[1].focused && !view.tasks[0].focused);
        // A window without a title is known by its program.
        assert_eq!(task_label(&view.tasks[1]), "app");
        let long = Task {
            id: 4,
            title: "A very long title of a window that goes on".to_string(),
            class: String::new(),
            icon: String::new(),
            focused: false,
            shown: true,
            minimized: false,
            floating: false,
            on_top: false,
            urgent: false,
            facts: Default::default(),
            app: String::new(),
        };
        let label = task_label(&long);
        // (Cut at 24 letters; a space the cut ends on is left out.)
        assert_eq!(label, "A very long title of a…");
        assert!(label.ends_with('…') && label.starts_with("A very long title"));
    }

    #[test]
    fn the_wallpapers_accent_is_read_from_the_state() {
        assert_eq!(
            accent(&serde_json::json!({"accent_rgb": 0xE63939})),
            Some((230, 57, 57))
        );
        // The configuration's own accent holds: nothing is named.
        assert_eq!(accent(&serde_json::json!({"accent_rgb": null})), None);
        assert_eq!(accent(&serde_json::json!({})), None);
    }
    use serde_json::json;

    fn state() -> Value {
        json!({"monitors": [
            {"name": "gevrek-1", "connector": "DP-1", "is_focused": true, "workspace": {"id": 2},
             "workspaces": [
                {"id": 1, "name": "1", "layout_type": "Dwindle", "detailed_windows": [{"title": "mail", "is_focused": false}]},
                {"id": 2, "name": "2", "layout_type": "MasterStack", "detailed_windows": [
                    {"title": "editor", "is_focused": false}, {"title": "terminal", "is_focused": true}]},
                {"id": 3, "name": "3", "layout_type": "Grid", "detailed_windows": []}]},
            {"name": "HEADLESS-2", "connector": "", "is_focused": false, "workspace": {"id": 9},
             "workspaces": [{"id": 9, "name": "9", "layout_type": "Columns", "detailed_windows": []}]},
        ]})
    }

    /// The state as the window manager gives it on Windows: displays by
    /// the name of their model, the panel's rectangle with each.
    fn windows_state() -> Value {
        json!({
            "active_binding_submap": "default",
            "notices": [{"id": "a", "title": "Shift and drag", "text": "FancyZones has it too."}],
            "monitors": [
                {"name": "Monitor ACM2702 (1)", "connector": "", "is_focused": true,
                 "position": {"x": 0.0, "y": 0.0}, "size": {"width": 2560, "height": 1440},
                 "bar_position": {"x": 6.0, "y": 6.0}, "bar_size": {"width": 2548, "height": 36},
                 "workspace": {"id": 1},
                 "workspaces": [
                    {"id": 1, "name": "Workspace 1", "layout_type": "BSP", "tiling_enabled": true,
                     "total_windows": 2, "detailed_windows": [],
                     "windows": [{"title": "notes", "is_focused": true}]},
                    {"id": 2, "name": "mail", "layout_type": "BSP", "tiling_enabled": true,
                     "total_windows": 3, "detailed_windows": []}]},
                {"name": "Monitor ACM2702 (2)", "connector": "", "is_focused": false,
                 "position": {"x": 2560.0, "y": 0.0}, "size": {"width": 2560, "height": 1440},
                 "bar_position": {"x": 2566.0, "y": 6.0}, "bar_size": {"width": 2548, "height": 36},
                 "workspace": {"id": 7},
                 "workspaces": [{"id": 7, "name": "", "layout_type": "Grid", "tiling_enabled": false,
                                 "total_windows": 0, "detailed_windows": []}]},
            ]
        })
    }

    #[test]
    fn a_displays_part_of_the_state_is_what_its_panel_shows() {
        let first = view(&state(), "DP-1").expect("the first display");
        let names: Vec<(&str, bool, usize)> = first
            .tabs
            .iter()
            .map(|tab| (tab.name.as_str(), tab.shown, tab.windows))
            .collect();
        assert_eq!(names, [("1", false, 1), ("2", true, 2), ("3", false, 0)]);
        assert_eq!(first.layout, "MasterStack");
        assert_eq!(first.title, "terminal");
        assert!(first.focused);
        assert!(!first.floating);
        // A display known by its name only (one without a connector).
        let second = view(&state(), "HEADLESS-2").expect("the second display");
        assert_eq!(second.tabs.len(), 1);
        assert_eq!(second.title, "");
        assert!(!second.focused);
        assert!(view(&state(), "HDMI-A-1").is_none());
    }

    #[test]
    fn a_workspace_is_shown_by_its_name_or_by_its_number() {
        assert_eq!(tab_label("Workspace", 0), "1");
        assert_eq!(tab_label("", 2), "3");
        assert_eq!(tab_label("Workspace 4", 3), "4");
        assert_eq!(tab_label("code", 1), "code");
        assert_eq!(tab_label("Workspace four", 3), "Workspace four");
        assert_eq!(tab_label("2", 1), "2");
    }

    #[test]
    fn a_notice_is_told_once_when_it_arises_and_again_when_it_comes_back() {
        let notice = |id: &str| Notice {
            id: id.to_string(),
            title: format!("about {id}"),
            text: String::new(),
        };
        let mut told = std::collections::HashSet::new();
        let first = arisen(&[notice("keys")], &mut told);
        assert_eq!(first, [notice("keys")]);
        // The state is asked for again and says the same: nothing new.
        assert!(arisen(&[notice("keys")], &mut told).is_empty());
        // Another arises beside it.
        assert_eq!(
            arisen(&[notice("keys"), notice("zones")], &mut told),
            [notice("zones")]
        );
        // The first went; later it is there again.
        assert!(arisen(&[notice("zones")], &mut told).is_empty());
        assert_eq!(
            arisen(&[notice("zones"), notice("keys")], &mut told),
            [notice("keys")]
        );
        assert!(arisen(&[], &mut told).is_empty() && told.is_empty());
    }

    #[test]
    fn the_state_on_windows_is_read_as_the_bar_before_read_it() {
        let state = windows_state();
        let first = view(&state, "Monitor ACM2702 (1)").expect("the first display");
        let tabs: Vec<(&str, usize)> = first
            .tabs
            .iter()
            .map(|tab| (tab.label.as_str(), tab.windows))
            .collect();
        // Windows are counted where they are not listed one by one.
        assert_eq!(tabs, [("1", 2), ("mail", 3)]);
        // The title, where only the short list of windows has it.
        assert_eq!(first.title, "notes");
        let second = view(&state, "Monitor ACM2702 (2)").expect("the second display");
        assert_eq!(second.tabs[0].label, "1");
        assert!(second.floating);
        assert_eq!(notices(&state).len(), 1);
        assert_eq!(notices(&state)[0].title, "Shift and drag");
        assert_eq!(notices(&state)[0].id, "a");
        assert_eq!(mode(&state), "");
        assert_eq!(mode(&json!({"active_binding_submap": "resize"})), "resize");
        assert_eq!(notices_label(1), "1 notice");
        assert_eq!(notices_label(3), "3 notices");
    }

    #[test]
    fn a_panel_is_where_the_window_manager_keeps_room_for_it_on_each_display() {
        let found = places(&windows_state());
        assert_eq!(
            found,
            [
                ("Monitor ACM2702 (1)".to_string(), (6, 6, 2548, 36)),
                ("Monitor ACM2702 (2)".to_string(), (2566, 6, 2548, 36)),
            ]
        );
        // No panel in the configuration: the state has no rectangle, and
        // no panel is wanted. (The first state has none.)
        assert!(places(&state()).is_empty());
        // Two displays that came with one name are still two panels, and
        // one without a name has one too.
        let twins = json!({"monitors": [
            {"name": "Monitor X", "bar_position": {"x": 0.0, "y": 0.0}, "bar_size": {"width": 800, "height": 30}},
            {"name": "Monitor X", "bar_position": {"x": 800.0, "y": 0.0}, "bar_size": {"width": 800, "height": 30}},
            {"name": "", "bar_position": {"x": 1600.0, "y": 0.0}, "bar_size": {"width": 800, "height": 30}},
            {"name": "Monitor Y", "bar_position": {"x": 0.0, "y": 0.0}, "bar_size": {"width": 0, "height": 30}},
        ]});
        let names: Vec<String> = places(&twins).into_iter().map(|(name, _)| name).collect();
        assert_eq!(names, ["Monitor X", "Monitor X #1", "#2"]);
    }

    #[test]
    fn the_panels_that_are_open_are_brought_in_line_with_the_ones_wanted() {
        let at = |name: &str, x: i32| (name.to_string(), (x, 6, 800, 36));
        // Nothing open, two wanted.
        let first = plan(&[], &[at("one", 0), at("two", 800)]);
        assert_eq!(first.open, [at("one", 0), at("two", 800)]);
        assert!(first.close.is_empty() && first.put.is_empty());
        // Nothing changed: nothing to do.
        assert_eq!(
            plan(
                &[at("one", 0), at("two", 800)],
                &[at("one", 0), at("two", 800)]
            ),
            Plan::default()
        );
        // A display went, another moved, a third came.
        let later = plan(
            &[at("one", 0), at("two", 800)],
            &[at("two", 0), at("three", 800)],
        );
        assert_eq!(later.close, ["one"]);
        assert_eq!(later.put, [at("two", 0)]);
        assert_eq!(later.open, [at("three", 800)]);
        // Switched off: all go.
        assert_eq!(plan(&[at("one", 0)], &[]).close, ["one"]);
    }

    #[test]
    fn the_panel_asks_for_the_state_after_what_changes_it_and_not_after_the_rest() {
        for kind in [
            "workspace.switched",
            "workspace.renamed",
            "layout.changed",
            "output.added",
            "window.created",
            "window.destroyed",
            "window.focused",
            "window.metadata_changed",
            "window.drag_ended",
            "window.workspace_changed",
            "dispatch.succeeded",
            "configuration.reloaded",
        ] {
            assert!(follows(kind), "{kind}");
        }
        // These come many times a second while a window is dragged or a
        // gesture is made, and change nothing a panel shows.
        for kind in [
            "window.moved",
            "window.resized",
            "window.drag_started",
            "gesture.updated",
            "binding.triggered",
            "shell.command",
            "dispatch.failed",
            "runtime.stopping",
        ] {
            assert!(!follows(kind), "{kind}");
        }
    }

    #[test]
    fn a_window_the_state_never_had_is_no_reason_to_ask_when_it_goes() {
        let state = json!({"monitors": [{"workspaces": [
            {"windows": [{"window_id": 7}], "detailed_windows": [{"window_id": 8}]},
            {"windows": [], "detailed_windows": [{"window_id": 9}]},
        ]}]});
        let known = windows(&state);
        assert_eq!(known.len(), 3);
        // A tooltip of some program closed: not among the windows.
        assert!(!concerns("window.destroyed", Some(1234), &known));
        assert!(!concerns("window.metadata_changed", Some(1234), &known));
        assert!(!concerns("window.unmapped", Some(1234), &known));
        // One of the windows closed, or has another title.
        assert!(concerns("window.destroyed", Some(8), &known));
        assert!(concerns("window.metadata_changed", Some(7), &known));
        // Not said which window: asked, to be sure.
        assert!(concerns("window.destroyed", None, &known));
        // A window that is new cannot be known yet, and the focus may have
        // left the windows the state has.
        assert!(concerns("window.created", Some(1234), &known));
        assert!(concerns("window.focused", Some(1234), &known));
        assert!(concerns("workspace.switched", None, &known));
        // What changes nothing on a panel stays so.
        assert!(!concerns("window.moved", Some(8), &known));
        // A window let go of, or told to be on another workspace or
        // display: asked, whichever window it is.
        assert!(concerns("window.drag_ended", Some(8), &known));
        assert!(concerns("window.workspace_changed", None, &known));
    }

    /// Two displays side by side as the window manager tells of them,
    /// each with two workspaces. The rectangles are what they are on a
    /// desktop in use, and say nothing of whose a window is: `2` floats
    /// across the edge with most of it on the second display, `3` is on a
    /// workspace that is put away (below its display), `4` is minimized,
    /// and `6` is on its way in from beside its display, over the first.
    fn two_displays() -> Value {
        let window = |id: u64, title: &str, x: i32, y: i32, focused: bool| {
            json!({"window_id": id, "title": title, "class": "app", "is_focused": focused,
                   "position": {"x": x, "y": y}, "size": {"width": 1600, "height": 900}})
        };
        json!({"monitors": [
            {"name": "Monitor GSM5B7F", "connector": "", "is_primary": true, "is_focused": true,
             "position": {"x": 0, "y": 0}, "size": {"width": 2560, "height": 1440},
             "workspace": {"id": 0, "name": "Saturn"},
             "workspaces": [
                {"id": 0, "name": "Saturn", "layout_type": "Dwindle", "total_windows": 2,
                 "detailed_windows": [window(1, "editor", 0, 40, true),
                                      window(2, "notes", 1700, 200, false)]},
                {"id": 1, "name": "Web", "layout_type": "Floating", "total_windows": 2,
                 "detailed_windows": [window(3, "browser", 300, 1500, true),
                                      window(4, "mail", -32000, -32000, false)]}]},
            {"name": "Monitor GSM5C4D", "connector": "", "is_primary": false, "is_focused": false,
             "position": {"x": 2560, "y": 0}, "size": {"width": 2560, "height": 1440},
             "workspace": {"id": 1, "name": "Web"},
             "workspaces": [
                {"id": 0, "name": "Saturn", "layout_type": "Dwindle", "total_windows": 1,
                 "detailed_windows": [window(5, "terminal", 2600, 1500, true)]},
                {"id": 1, "name": "Web", "layout_type": "Floating", "total_windows": 1,
                 "detailed_windows": [window(6, "video", 400, 40, true)]}]},
        ]})
    }

    /// What was reported: a window of one display in the taskbar of the
    /// other's panel. A panel has the windows of its own display's
    /// workspaces, as the window manager lists them, and of no other,
    /// wherever on the desktop their rectangles are.
    #[test]
    fn a_panel_has_its_own_displays_windows_and_no_others() {
        let state = two_displays();
        let ids = |tasks: &[Task]| tasks.iter().map(|task| task.id).collect::<Vec<u64>>();
        let views: Vec<(String, View)> = displays(&state)
            .into_iter()
            .enumerate()
            .map(|(index, (name, monitor))| (name, view_at(monitor, Some(index))))
            .collect();
        let (first, second) = (&views[0].1, &views[1].1);
        assert_eq!(ids(&first.tasks), [1, 2], "the shown workspace's");
        assert_eq!(ids(&first.all_tasks), [1, 2, 3, 4], "every workspace's");
        assert_eq!(ids(&second.tasks), [6]);
        assert_eq!(ids(&second.all_tasks), [5, 6]);
        // No window is on two panels, and none of the state's is on none.
        let mut all: Vec<u64> = ids(&first.all_tasks);
        all.extend(ids(&second.all_tasks));
        all.sort_unstable();
        assert_eq!(all, [1, 2, 3, 4, 5, 6]);
        // The same of the tabs, their counts and the title a panel shows.
        let tabs = |view: &View| {
            view.tabs
                .iter()
                .map(|tab| (tab.name.clone(), tab.shown, tab.windows))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            tabs(first),
            [
                ("Saturn".to_string(), true, 2),
                ("Web".to_string(), false, 2)
            ]
        );
        assert_eq!(
            tabs(second),
            [
                ("Saturn".to_string(), false, 1),
                ("Web".to_string(), true, 1)
            ]
        );
        assert_eq!(
            (first.title.as_str(), second.title.as_str()),
            ("editor", "video")
        );
        assert!(first.focused && !second.focused);
    }

    /// The menu of a window of the taskbar: the window floats and is kept
    /// on top as the state says, a tiled one cannot be kept on top, and
    /// the line asks for the other of what it is.
    #[test]
    fn the_menu_of_a_window_keeps_a_floating_one_on_top_or_lets_it_go() {
        use gevrek_model::command::{DispatchCommand, WindowSelector};
        let monitor = serde_json::json!({
            "is_focused": true, "workspace": {"id": 1}, "workspaces": [
                {"id": 1, "name": "1", "detailed_windows": [
                    {"window_id": 1, "title": "tiled", "is_floating": false},
                    {"window_id": 2, "title": "floating", "is_floating": true},
                    {"window_id": 3, "title": "pinned", "is_floating": true, "is_always_on_top": true},
                ]},
            ]
        });
        let view = view_of(&monitor);
        let [tiled, floating, pinned] = [&view.tasks[0], &view.tasks[1], &view.tasks[2]];
        assert!(!tiled.floating && floating.floating && pinned.on_top && !floating.on_top);
        assert!(TaskAction::Centre.live(tiled));
        assert!(!TaskAction::OnTop.live(tiled));
        assert!(TaskAction::OnTop.live(floating) && TaskAction::OnTop.live(pinned));
        let asked = |task: &Task| -> DispatchCommand {
            serde_json::from_str(&TaskAction::OnTop.command(&view, task).unwrap()).unwrap()
        };
        assert_eq!(
            asked(floating),
            DispatchCommand::SetWindowPinned {
                selector: WindowSelector::Handle(2),
                enabled: true
            }
        );
        assert_eq!(
            asked(pinned),
            DispatchCommand::SetWindowPinned {
                selector: WindowSelector::Handle(3),
                enabled: false
            }
        );
        let centred: DispatchCommand =
            serde_json::from_str(&TaskAction::Centre.command(&view, tiled).unwrap()).unwrap();
        assert!(matches!(
            centred,
            DispatchCommand::ToggleWindowCentered { .. }
        ));
    }

    /// A press on a panel is for that panel's display: its workspace of
    /// that name (both displays have a `Web`), and a window brought to
    /// the middle comes to the middle of that display.
    #[test]
    fn a_press_on_a_panel_is_for_its_own_display() {
        use gevrek_model::command::{DispatchCommand, MonitorTarget, WorkspaceSelector};
        let state = two_displays();
        for (name, monitor) in displays(&state) {
            let view = view_of(monitor);
            let web = view.tabs.iter().position(|tab| tab.name == "Web").unwrap();
            let shown: DispatchCommand =
                serde_json::from_str(&show_tab(&view, web).unwrap()).unwrap();
            assert_eq!(
                shown,
                DispatchCommand::FocusMonitorWorkspace {
                    target: MonitorTarget::Name(name.clone()),
                    workspace: WorkspaceSelector::Name("Web".to_string()),
                }
            );
            let centred: DispatchCommand =
                serde_json::from_str(&centre_window(&view, 3).unwrap()).unwrap();
            assert!(
                matches!(&centred, DispatchCommand::ToggleWindowCentered {
                    target: MonitorTarget::Name(display), ..
                } if *display == name),
                "{centred:?}"
            );
            // The wheel goes round this display's workspaces.
            let next = wheel_to(&view, 1).unwrap();
            assert!(next < view.tabs.len() && !view.tabs[next].shown);
        }
    }

    /// The state after a window was dragged to the other display: it is
    /// that display's, and gone from the one it left.
    #[test]
    fn a_window_that_went_to_the_other_display_is_on_that_panel_alone() {
        let mut state = two_displays();
        let moved = state["monitors"][0]["workspaces"][0]["detailed_windows"]
            .as_array_mut()
            .unwrap()
            .remove(1);
        state["monitors"][1]["workspaces"][1]["detailed_windows"]
            .as_array_mut()
            .unwrap()
            .push(moved);
        let ids = |index: usize| {
            view_of(&state["monitors"][index])
                .all_tasks
                .iter()
                .map(|task| task.id)
                .collect::<Vec<u64>>()
        };
        assert_eq!(ids(0), [1, 3, 4]);
        assert_eq!(ids(1), [5, 6, 2]);
    }

    /// On Linux a panel asks for its display by the connector's name. A
    /// display whose name is what another's connector is called is not
    /// that other one.
    #[test]
    fn a_display_is_found_by_its_connector_before_any_name() {
        let state = json!({"monitors": [
            {"name": "DP-2", "connector": "DP-1", "workspace": {"id": 1},
             "workspaces": [{"id": 1, "name": "one", "detailed_windows": [{"window_id": 1}]}]},
            {"name": "Second", "connector": "DP-2", "workspace": {"id": 2},
             "workspaces": [{"id": 2, "name": "two", "detailed_windows": [{"window_id": 2}]}]},
        ]});
        let ids = |output: &str| {
            view(&state, output)
                .map(|view| view.tasks.iter().map(|task| task.id).collect::<Vec<u64>>())
        };
        assert_eq!(ids("DP-1"), Some(vec![1]));
        assert_eq!(
            ids("DP-2"),
            Some(vec![2]),
            "the display on DP-2, not the one called so"
        );
        assert_eq!(ids("Second"), Some(vec![2]));
        assert_eq!(ids("HDMI-1"), None);
    }

    #[test]
    fn a_panel_is_drawn_again_only_when_what_it_shows_changed() {
        // What a panel shows is compared as a whole: a state that says the
        // same again (after a window was only moved) is no reason to draw.
        let before = view(&windows_state(), "Monitor ACM2702 (1)");
        let mut state = windows_state();
        state["monitors"][0]["workspaces"][0]["windows"][0]["position"] = json!({"x": 5.0});
        assert_eq!(view(&state, "Monitor ACM2702 (1)"), before);
        state["monitors"][0]["workspaces"][0]["windows"][0]["title"] = json!("other");
        assert_ne!(view(&state, "Monitor ACM2702 (1)"), before);
    }

    #[test]
    fn a_wheel_turned_fast_counts_on_from_where_it_was_heading() {
        // Three workspaces, the second shown; the panel is not told of
        // anything while the wheel turns.
        let view = view(&state(), "DP-1").expect("the first output");
        assert_eq!(view.tabs.iter().position(|tab| tab.shown), Some(1));
        let start = std::time::Instant::now();
        let after = |ms| start + std::time::Duration::from_millis(ms);
        let mut wheel = Wheel::default();
        assert_eq!(wheel.turn(&view, -1.0, after(0)), Some(2));
        assert_eq!(wheel.turn(&view, -1.0, after(30)), Some(0), "not 2 again");
        // Back to the one that is still shown here: asked for, since the
        // window manager is on its way elsewhere.
        assert_eq!(wheel.turn(&view, -1.0, after(60)), Some(1));
        // Half a notch is nothing yet.
        assert_eq!(wheel.turn(&view, -0.5, after(90)), None);
        // Long after, with the panel still showing the second (the switch
        // did not happen): counted from what is shown.
        assert_eq!(wheel.turn(&view, 1.5, after(5000)), Some(0));
        // One workspace: nowhere to go.
        let lone = super::view(&state(), "HEADLESS-2").expect("the second display");
        assert_eq!(Wheel::default().turn(&lone, 1.0, after(0)), None);
    }

    #[test]
    fn the_wheel_goes_through_the_workspaces_a_notch_at_a_time() {
        let first = view(&state(), "DP-1").expect("the first display");
        // The second of three is shown.
        assert_eq!(wheel_to(&first, 1), Some(2));
        assert_eq!(wheel_to(&first, -1), Some(0));
        // Round the end, as the window manager's own next goes.
        assert_eq!(wheel_to(&first, 2), Some(0));
        assert_eq!(wheel_to(&first, -2), Some(2));
        assert_eq!(wheel_to(&first, 3), None, "once round is where it was");
        assert_eq!(wheel_to(&first, 0), None);
        let lone = view(&state(), "HEADLESS-2").expect("the second display");
        assert_eq!(wheel_to(&lone, 1), None);
        assert_eq!(wheel_to(&View::default(), 1), None);

        // A notch towards the user is the next workspace.
        let mut turned = -1.0;
        assert_eq!(steps(&mut turned), 1);
        assert_eq!(turned, 0.0);
        // Parts of a notch (a touchpad) add up.
        let mut turned = 0.0;
        let mut went = 0;
        for _ in 0..5 {
            turned += notches(egui::MouseWheelUnit::Point, 10.0);
            went += steps(&mut turned);
        }
        assert_eq!(went, -1);
        assert_eq!(notches(egui::MouseWheelUnit::Line, 2.0), 2.0);
    }

    #[test]
    fn a_module_this_system_cannot_do_is_left_out_and_named() {
        assert!(works_here(&PanelModule::Workspaces));
        assert!(works_here(&PanelModule::Layout));
        assert!(works_here(&PanelModule::Title));
        assert!(works_here(&PanelModule::Clock));
        assert!(works_here(&PanelModule::Stats));
        assert!(works_here(&PanelModule::Spacer));
        assert!(!works_here(&PanelModule::Other("weather".to_string())));
        let mut bar = PanelProfile::default();
        bar.left.insert(0, PanelModule::Launcher);
        bar.right.push(PanelModule::Power);
        bar.right.push(PanelModule::Power);
        bar.centre.push(PanelModule::Other("weather".to_string()));
        let out = left_out(std::slice::from_ref(&bar));
        assert!(out.contains(&PanelModule::Other("weather".to_string())));
        // The launcher is there on every system.
        assert!(works_here(&PanelModule::Launcher));
        assert!(!out.contains(&PanelModule::Launcher));
        // The notifications and the power menu are the shell's own
        // surfaces, on every system.
        assert!(works_here(&PanelModule::Notifications));
        assert!(works_here(&PanelModule::Power));
        assert_eq!(out.len(), 1);
        // One that is not known is named once, however often it stands.
        bar.left.push(PanelModule::Other("weather".to_string()));
        assert_eq!(left_out(std::slice::from_ref(&bar)).len(), 1);
    }

    #[test]
    fn a_surface_in_the_corner_keeps_clear_of_a_panel_at_the_top() {
        let found = rooms(&windows_state());
        assert_eq!(found.len(), 2);
        // No room for windows is told there: all of the display counts.
        assert_eq!(found[0].work, (0, 0, 2560, 1440));
        assert_eq!(found[0].bars, [(6, 6, 2548, 36)]);
        assert_eq!(found[0].scale, 1.0);
        assert!(found[0].focused && !found[1].focused);
        // Under the panel, at the right.
        assert_eq!(corner(&found[0], (380, 100), 12), (2168, 54, 380, 100));
        assert_eq!(corner(&found[1], (380, 100), 12), (4728, 54, 380, 100));
        // The room for windows where the state tells it (a taskbar at the
        // bottom), a panel at the bottom, and a scale.
        let state = json!({"monitors": [{
            "position": {"x": 0.0, "y": 0.0}, "size": {"width": 1920, "height": 1080},
            "work_position": {"x": 0.0, "y": 0.0}, "work_size": {"width": 1920, "height": 1032},
            "bar_position": {"x": 0.0, "y": 996.0}, "bar_size": {"width": 1920, "height": 36},
            "scale": 1.5,
        }]});
        let room = &rooms(&state)[0];
        assert_eq!(room.work, (0, 0, 1920, 1032));
        assert_eq!(room.scale, 1.5);
        assert_eq!(corner(room, (570, 150), 18), (1332, 18, 570, 150));
        // No panel: at the top of the room. Never more than there is.
        let bare = Room {
            work: (0, 0, 800, 600),
            bars: Vec::new(),
            scale: 1.0,
            focused: true,
            name: String::new(),
        };
        assert_eq!(corner(&bare, (380, 100), 12), (408, 12, 380, 100));
        // Any corner of the room.
        use gevrek_model::settings::NotificationCorner as Corner;
        assert_eq!(
            corner_at(&bare, (380, 100), 12, Corner::TopLeft),
            (12, 12, 380, 100)
        );
        assert_eq!(
            corner_at(&bare, (380, 100), 12, Corner::BottomRight),
            (408, 488, 380, 100)
        );
        assert_eq!(
            corner_at(&bare, (380, 100), 12, Corner::BottomLeft),
            (12, 488, 380, 100)
        );
        // Over a panel at the bottom, under one at the top.
        let low = Room {
            bars: vec![(6, 558, 788, 36)],
            ..bare.clone()
        };
        assert_eq!(
            corner_at(&low, (380, 100), 12, Corner::BottomRight),
            (408, 446, 380, 100)
        );
        assert_eq!(
            corner_at(&low, (380, 100), 12, Corner::TopRight),
            (408, 12, 380, 100)
        );
        assert_eq!(corner(&bare, (380, 5000), 12), (408, 12, 380, 576));
        assert_eq!(corner(&bare, (5000, 100), 12).2, 776);
        assert!(rooms(&json!({"monitors": [{"name": "x"}]})).is_empty());
    }

    #[test]
    fn a_tab_names_its_workspace_and_its_display_whatever_it_is_shown_by() {
        use gevrek_model::command::{DispatchCommand, MonitorTarget, WorkspaceSelector};
        let state = json!({"monitors": [
            {"name": "Left", "connector": "DP-1", "is_primary": true, "workspace": {"id": 4}, "workspaces": [
                {"id": 4, "name": "1", "title": "Mail", "configured": true},
                {"id": 5, "name": "2", "title": "2", "configured": true},
                {"id": 9, "name": "10", "title": "10"}
            ]},
            {"name": "Right", "connector": "DP-2", "workspace": {"id": 6}, "workspaces": [
                {"id": 6, "name": "1", "title": "1", "configured": true},
                // (A window manager that tells no title: the name.)
                {"id": 7, "name": "Workspace 2"}
            ]}
        ]});
        let left = view(&state, "DP-1").expect("the left display");
        let right = view(&state, "DP-2").expect("the right display");
        let labels = |view: &View| -> Vec<String> {
            view.tabs.iter().map(|tab| tab.label.clone()).collect()
        };
        assert_eq!(labels(&left), ["Mail", "2", "10"]);
        assert_eq!(labels(&right), ["1", "2"]);
        assert_eq!(left.tabs[0].name, "1");
        assert!(left.tabs[0].configured && !left.tabs[2].configured);
        assert_eq!(
            (left.place.name(), left.place.index, left.place.primary),
            ("DP-1", Some(0), true)
        );
        assert!(right.place.is_called("right") && right.place.index == Some(1));

        // Shown by the display's name and the workspace's, not by a place
        // among the tabs that may be another by now.
        let shown: DispatchCommand =
            serde_json::from_str(&show_tab(&left, 0).expect("a tab")).expect("a command");
        assert_eq!(
            shown,
            DispatchCommand::FocusMonitorWorkspace {
                target: MonitorTarget::Name("DP-1".to_string()),
                workspace: WorkspaceSelector::Name("1".to_string()),
            }
        );
        // A tab that is not there asks for nothing (and makes nothing).
        assert!(show_tab(&left, 3).is_none());
    }

    #[test]
    fn a_new_name_for_a_tab_is_a_title_on_its_display_alone() {
        use gevrek_model::settings::DisplayRef;
        let config = gevrek_model::examples::starting_configuration();
        let (left, right) = (DisplayRef::named("DP-1"), DisplayRef::named("DP-2"));
        let label = |config: &gevrek_model::Config, display: &DisplayRef, name: &str| {
            config
                .desktop
                .workspace_on(display, name)
                .map(|profile| profile.label().to_string())
        };
        let Renaming::Apply(first) = renaming(Some(&config), &left, "1", " Mail ") else {
            panic!("a title is written down");
        };
        assert_eq!(label(&first, &left, "1").as_deref(), Some("Mail"));
        assert_eq!(label(&first, &right, "1").as_deref(), Some("1"));
        // As often as one likes, each on what the one before left.
        let Renaming::Apply(second) = renaming(Some(&first), &left, "1", "Post") else {
            panic!("a second title is written down");
        };
        assert_eq!(label(&second, &left, "1").as_deref(), Some("Post"));
        assert_eq!(
            second.desktop.workspaces.len(),
            first.desktop.workspaces.len()
        );
        assert!(second.desktop.validate().is_empty());
        // The keys are what they were.
        assert_eq!(
            serde_json::to_value(&second.desktop.bindings).unwrap(),
            serde_json::to_value(&config.desktop.bindings).unwrap()
        );

        assert!(matches!(
            renaming(Some(&second), &left, "1", "Post"),
            Renaming::Nothing
        ));
        // What another workspace of the display is called: said, not done.
        assert!(matches!(
            renaming(Some(&second), &left, "2", "post"),
            Renaming::Refused(_)
        ));
        assert!(matches!(
            renaming(Some(&second), &left, "2", "3"),
            Renaming::Refused(_)
        ));
        // On the other display the title is free.
        assert!(matches!(
            renaming(Some(&second), &right, "2", "Post"),
            Renaming::Apply(_)
        ));
        assert!(matches!(
            renaming(None, &left, "1", "x"),
            Renaming::Refused(_)
        ));

        // A workspace of the moment is written down for its display, so
        // that the name it was given lasts.
        let Renaming::Apply(kept) = renaming(Some(&second), &left, "12", "Music") else {
            panic!("a workspace of the moment is kept");
        };
        assert_eq!(label(&kept, &left, "12").as_deref(), Some("Music"));
        assert_eq!(label(&kept, &right, "12"), None);
        assert!(kept.desktop.validate().is_empty());
        assert!(matches!(
            renaming(Some(&second), &left, "12", "Post"),
            Renaming::Refused(_)
        ));
    }

    #[test]
    fn a_display_has_the_panels_the_configuration_gives_it() {
        use gevrek_model::settings::{DisplayRef, PanelOn};
        let common = PanelProfile {
            not_on: vec!["DP-2".to_string()],
            ..PanelProfile::default()
        };
        let own = PanelProfile {
            id: "second".to_string(),
            on: PanelOn::Only,
            only_on: vec!["dp-2".to_string()],
            left: vec![PanelModule::Clock],
            ..PanelProfile::default()
        };
        let rail = PanelProfile {
            id: "rail".to_string(),
            edge: PanelEdge::Left,
            ..PanelProfile::default()
        };
        let bars = [common, own, rail];
        // A display the window manager calls one thing and whose
        // connector is another: the panel that names its connector is its.
        let second = DisplayRef {
            names: vec!["Monitor B".to_string(), "DP-2".to_string()],
            index: Some(1),
            primary: false,
        };
        let first = DisplayRef::named("Monitor A");
        let id = |found: Option<&PanelProfile>| found.map(|bar| bar.id.clone());
        assert_eq!(
            id(bar_on(&bars, "second", "Monitor B", &second)).as_deref(),
            Some("second")
        );
        assert_eq!(id(bar_on(&bars, "main", "Monitor B", &second)), None);
        assert_eq!(
            id(bar_on(&bars, "main", "Monitor A", &first)).as_deref(),
            Some("main")
        );
        assert_eq!(id(bar_on(&bars, "second", "Monitor A", &first)), None);
        // One that is on every display is on both.
        assert!(bar_on(&bars, "RAIL", "Monitor A", &first).is_some());
        assert!(bar_on(&bars, "rail", "Monitor B", &second).is_some());
        // Not told which: the first that is on the display.
        assert_eq!(
            id(bar_on(&bars, "", "Monitor B", &second)).as_deref(),
            Some("second")
        );
        assert_eq!(
            id(bar_on(&bars, "", "Monitor A", &first)).as_deref(),
            Some("main")
        );
        // A display known by its name alone, which is the one asked by.
        assert!(bar_on(&bars, "second", "DP-2", &DisplayRef::default()).is_some());
    }

    #[test]
    fn each_panel_of_a_display_has_a_key_and_a_place_of_its_own() {
        let state = json!({"monitors": [
            {"name": "Monitor A",
             "position": {"x": 0.0, "y": 0.0}, "size": {"width": 1920, "height": 1080},
             "bar_position": {"x": 0.0, "y": 0.0}, "bar_size": {"width": 1920, "height": 30},
             "panels": [
                {"id": "main", "position": {"x": 0.0, "y": 0.0}, "size": {"width": 1920, "height": 30}},
                {"id": "rail", "position": {"x": 0.0, "y": 30.0}, "size": {"width": 40, "height": 1050}},
                {"id": "gone", "position": {"x": 0.0, "y": 0.0}, "size": {"width": 0, "height": 30}},
             ]},
            // A window manager that tells of one panel and not which.
            {"name": "Monitor B",
             "bar_position": {"x": 1920.0, "y": 0.0}, "bar_size": {"width": 1920, "height": 30}},
        ]});
        let found = places(&state);
        assert_eq!(found.len(), 3);
        assert_eq!(
            (key_display(&found[0].0), key_panel(&found[0].0), found[0].1),
            ("Monitor A", "main", (0, 0, 1920, 30))
        );
        assert_eq!(
            (key_display(&found[1].0), key_panel(&found[1].0), found[1].1),
            ("Monitor A", "rail", (0, 30, 40, 1050))
        );
        assert_eq!(found[2].0, "Monitor B");
        assert_eq!(
            (key_display(&found[2].0), key_panel(&found[2].0)),
            ("Monitor B", "")
        );
        assert_ne!(found[0].0, found[1].0);
        // A surface in a corner keeps clear of each: under the one at
        // the top, right of the one down the left side.
        let room = &rooms(&state)[0];
        assert_eq!(room.bars.len(), 2);
        use gevrek_model::settings::NotificationCorner as Corner;
        let (x, y, _, _) = corner_at(room, (300, 100), 10, Corner::TopLeft);
        assert_eq!((x, y), (50, 40));
    }

    #[test]
    fn a_workspace_of_a_display_is_shown_by_a_command_the_model_reads() {
        use gevrek_model::command::{DispatchCommand, MonitorTarget, WorkspaceSelector};
        let here: DispatchCommand =
            serde_json::from_str(&show_workspace_at("Monitor X", true, 2, "")).expect("a command");
        assert_eq!(
            here,
            DispatchCommand::SwitchWorkspaceSelector {
                selector: WorkspaceSelector::Index(2)
            }
        );
        // On a display without the keyboard, the display is named.
        let there: DispatchCommand =
            serde_json::from_str(&show_workspace_at("Monitor X", false, 2, " "))
                .expect("a command");
        assert_eq!(
            there,
            DispatchCommand::FocusMonitorWorkspace {
                target: MonitorTarget::Name("Monitor X".to_string()),
                workspace: WorkspaceSelector::Index(2)
            }
        );
        // One that has a name is shown by it, on its display, wherever
        // among the display's workspaces it is by then.
        for focused in [true, false] {
            let named: DispatchCommand =
                serde_json::from_str(&show_workspace_at("Monitor X", focused, 2, "mail"))
                    .expect("a command");
            assert_eq!(
                named,
                DispatchCommand::FocusMonitorWorkspace {
                    target: MonitorTarget::Name("Monitor X".to_string()),
                    workspace: WorkspaceSelector::Name("mail".to_string())
                }
            );
        }
    }

    #[test]
    fn a_layout_is_named_as_the_state_names_it_and_read_in_words() {
        use gevrek_model::layout::LayoutType;
        assert_eq!(layout_name(LayoutType::MasterStack), "MasterStack");
        assert_eq!(layout_label("MasterStack"), "Master stack");
        assert_eq!(
            layout_label("UltrawideVerticalStack"),
            "Ultrawide vertical stack"
        );
        assert_eq!(layout_label("BSP"), "BSP");
        let command: gevrek_model::command::DispatchCommand =
            serde_json::from_str(&set_layout(LayoutType::Grid)).unwrap();
        assert!(matches!(
            command,
            gevrek_model::command::DispatchCommand::SetLayout {
                layout: LayoutType::Grid
            }
        ));
    }

    #[test]
    fn the_command_of_a_tab_is_one_the_model_reads() {
        let command: gevrek_model::command::DispatchCommand =
            serde_json::from_str(&show_workspace("mail")).expect("a command");
        assert!(!matches!(
            command,
            gevrek_model::command::DispatchCommand::Unknown(_)
        ));
    }

    #[test]
    fn a_hint_comes_when_the_pointer_has_rested_and_goes_with_it() {
        let start = std::time::Instant::now();
        let at = |ms| start + std::time::Duration::from_millis(ms);
        let mut hints: Hints<u32> = Hints::default();
        assert_eq!(hints.step(None, start), HintStep::Nothing);
        assert_eq!(hints.step(Some("Power"), start), HintStep::Wait(HINT_AFTER));
        assert!(matches!(
            hints.step(Some("Power"), at(200)),
            HintStep::Wait(_)
        ));
        assert_eq!(hints.step(Some("Power"), at(460)), HintStep::Open(None));
        hints.shown = Some((7, "Power".to_string()));
        assert_eq!(hints.step(Some("Power"), at(900)), HintStep::Nothing);
        // On to the next thing: its hint at once, the old one away.
        assert_eq!(
            hints.step(Some("Launcher"), at(950)),
            HintStep::Open(Some(7))
        );
        hints.shown = Some((8, "Launcher".to_string()));
        // The pointer left: away, and the next one waits again.
        assert_eq!(hints.step(None, at(1000)), HintStep::Close(8));
        assert_eq!(hints.step(None, at(1010)), HintStep::Nothing);
        assert!(matches!(
            hints.step(Some("Launcher"), at(1020)),
            HintStep::Wait(_)
        ));
        // Moving on before it came starts the wait again.
        assert!(matches!(
            hints.step(Some("Power"), at(1400)),
            HintStep::Wait(_)
        ));
        assert!(matches!(
            hints.step(Some("Power"), at(1700)),
            HintStep::Wait(_)
        ));
        assert_eq!(hints.step(Some("Power"), at(1860)), HintStep::Open(None));
    }

    #[test]
    fn a_panel_narrower_than_its_display_stands_where_it_is_told() {
        let whole = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1000.0, 36.0));
        let strip = strip_of(whole, 400.0, PanelAlign::Start, false);
        assert_eq!((strip.left(), strip.right()), (0.0, 400.0));
        let strip = strip_of(whole, 400.0, PanelAlign::Centre, false);
        assert_eq!((strip.left(), strip.right()), (300.0, 700.0));
        let strip = strip_of(whole, 400.0, PanelAlign::End, false);
        assert_eq!((strip.left(), strip.right()), (600.0, 1000.0));
        // Never wider than the display.
        assert_eq!(strip_of(whole, 5000.0, PanelAlign::Centre, false), whole);
        // Down a side: from the top.
        let side = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(40.0, 1000.0));
        let strip = strip_of(side, 300.0, PanelAlign::End, true);
        assert_eq!(
            (strip.top(), strip.bottom(), strip.width()),
            (700.0, 1000.0, 40.0)
        );
    }

    #[test]
    fn the_surface_follows_the_bars_edge_height_and_margin() {
        let mut bar = PanelProfile::default();
        let before = geometry(&bar, None);
        bar.right.clear();
        assert_eq!(
            geometry(&bar, None),
            before,
            "what it shows does not move the surface"
        );
        bar.height += 6;
        assert_ne!(geometry(&bar, None), before);
    }

    #[test]
    fn a_panel_is_drawn_with_what_it_shows_and_asks_for_nothing_by_itself() {
        // Drawn without a screen: every module's code runs.
        let bar = PanelProfile {
            left: vec![
                PanelModule::Launcher,
                PanelModule::Workspaces,
                PanelModule::Layout,
                PanelModule::Spacer,
                PanelModule::Stats,
            ],
            centre: vec![PanelModule::Title],
            right: vec![
                PanelModule::Notifications,
                PanelModule::Clock,
                PanelModule::Power,
                PanelModule::Sound,
                PanelModule::Battery,
                PanelModule::Network,
                PanelModule::Other("weather".to_string()),
            ],
            ..Default::default()
        };
        let view = view(&windows_state(), "Monitor ACM2702 (1)").expect("the display");
        let context = egui::Context::default();
        let mut wheel = Wheel::default();
        // (With the sound, a battery and a network to show: the modules
        // for them are drawn too when the panel has them.)
        let system = SystemView {
            volume: Some((40, false)),
            battery: Some(gevrek_system::status::Battery {
                percent: 12,
                charging: false,
            }),
            network: Some(gevrek_system::status::Network {
                connected: true,
                wireless: true,
                name: "Home".to_string(),
            }),
            brightness: Some(60),
            privacy: Default::default(),
        };
        let mut frame = |events: Vec<egui::Event>, notices: usize, mode: &str| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1200.0, 36.0),
                )),
                events,
                ..Default::default()
            };
            let mut asked = Asked::default();
            let mut output = context.run_ui(input, |ui| {
                asked = draw(
                    ui,
                    &Shown {
                        bar: &bar,
                        shadow: None,
                        icon_tint: None,
                        view: &view,
                        accent: egui::Color32::from_rgb(64, 224, 208),
                        quiet: false,
                        notices,
                        mode,
                        recording: false,
                        sharing: false,
                        privacy: None,
                        output: "Monitor ACM2702 (1)",
                        tray: &[],
                        system: &system,
                        keyboard: None,
                        extras: &Extras::default(),
                        slide: 0.0,
                        editing: false,
                        pins: &[],
                        order: &[],
                        pins_locked: false,
                        drop_over: None,
                        numbers: false,
                        keys: false,
                        lively: &Lively::default(),
                    },
                    Some(&mut wheel),
                );
            });
            // No screen takes the pictures egui made.
            output.textures_delta.clear();
            asked
        };
        // Twice: the middle is placed by how wide it was the first time.
        frame(Vec::new(), 2, "resize");
        // (It says which part of its surface it is: all of it, as a strip.)
        let mut quiet = frame(Vec::new(), 2, "resize");
        assert_eq!(quiet.reach.len(), 1);
        quiet.reach.clear();
        assert_eq!(quiet, Asked::default());

        // A notch of the wheel towards the user over it: the next workspace.
        let notch = egui::Event::MouseWheel {
            source: egui::MouseWheelSource::Wheel,
            unit: egui::MouseWheelUnit::Line,
            delta: egui::vec2(0.0, -1.0),
            phase: egui::TouchPhase::Move,
            modifiers: egui::Modifiers::NONE,
        };
        let asked = frame(vec![notch], 0, "");
        assert_eq!(asked.show, Some(1));
    }

    #[test]
    fn a_panels_corners_have_radii_of_their_own_and_curve_outward_at_its_edge() {
        let mut bar = PanelProfile {
            edge: PanelEdge::Top,
            height: 36,
            margin: 0,
            corner_radius: 8,
            ..Default::default()
        };
        // One radius for all, or each its own; square where a curve joins.
        assert_eq!(corners_of(&bar, [false; 4]), egui::CornerRadius::same(8));
        bar.corners = Some([0, 4, 12, 300]);
        let corners = corners_of(&bar, [false; 4]);
        assert_eq!(
            (corners.nw, corners.ne, corners.se, corners.sw),
            (0, 4, 12, 100)
        );
        let corners = corners_of(&bar, [false, false, true, true]);
        assert_eq!((corners.se, corners.sw), (0, 0));
        // The blur behind it follows the roundest of them.
        bar.blur = true;
        bar.opacity = 200;
        let reach = [egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(100.0, 36.0),
        )];
        assert_eq!(soft_parts(&bar, &reach, true)[0].radius, 100.0);

        // No curves asked: none.
        let whole = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 36.0));
        let room = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 48.0));
        assert!(flares(&bar, whole, whole, room).0.is_empty());
        bar.flare = 12;
        // From side to side: towards the windows at both ends, below it,
        // in the room the surface has beyond it; its lower corners square.
        let (curves, squared) = flares(&bar, whole, whole, room);
        assert_eq!(squared, [false, false, true, true]);
        assert_eq!(curves.len(), 2);
        assert_eq!(
            curves[0].square(),
            egui::Rect::from_min_max(egui::pos2(0.0, 36.0), egui::pos2(12.0, 48.0))
        );
        assert_eq!(
            curves[1].square(),
            egui::Rect::from_min_max(egui::pos2(1188.0, 36.0), egui::pos2(1200.0, 48.0))
        );
        // (And the surface is deeper by that much for it.)
        assert_eq!(
            overhang(&bar, None),
            if cfg!(target_os = "macos") { 0 } else { 12 }
        );
        // Without that room: not drawn.
        assert!(flares(&bar, whole, whole, whole).0.is_empty());
        // Its curve goes from the strip's edge to the display's, a
        // quarter of a circle about its centre.
        let curve = curves[0].curve();
        let (first, last) = (curve[0], *curve.last().expect("a curve"));
        assert!(
            (first - egui::pos2(12.0, 36.0)).length() < 0.01,
            "{first:?}"
        );
        assert!((last - egui::pos2(0.0, 48.0)).length() < 0.01, "{last:?}");
        for point in &curve {
            assert!(((*point - curves[0].centre).length() - 12.0).abs() < 0.01);
        }

        // Narrower than the display, in its middle: into the display
        // beside it, at the edge; its upper corners square. No deeper
        // than it is, and no deeper surface.
        bar.fit = PanelFit::Content;
        bar.flare = 50;
        let strip = egui::Rect::from_min_max(egui::pos2(400.0, 0.0), egui::pos2(800.0, 36.0));
        let (curves, squared) = flares(&bar, strip, whole, whole);
        assert_eq!(squared, [true, true, false, false]);
        assert_eq!(
            curves[0].square(),
            egui::Rect::from_min_max(egui::pos2(364.0, 0.0), egui::pos2(400.0, 36.0))
        );
        assert_eq!(
            curves[1].square(),
            egui::Rect::from_min_max(egui::pos2(800.0, 0.0), egui::pos2(836.0, 36.0))
        );
        assert_eq!(overhang(&bar, None), 0);
        // At the start of the edge: only at its other end.
        let start = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(400.0, 36.0));
        let (curves, squared) = flares(&bar, start, whole, whole);
        assert_eq!((curves.len(), squared), (1, [false, true, false, false]));
        // At the bottom, and down a side, the same turned.
        bar.edge = PanelEdge::Bottom;
        assert_eq!(
            flares(&bar, strip, whole, whole).1,
            [false, false, true, true]
        );
        bar.edge = PanelEdge::Left;
        let tall = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(36.0, 1000.0));
        let side = egui::Rect::from_min_max(egui::pos2(0.0, 300.0), egui::pos2(36.0, 700.0));
        let (curves, squared) = flares(&bar, side, tall, tall);
        assert_eq!(squared, [true, false, false, true]);
        assert_eq!(
            curves[0].square(),
            egui::Rect::from_min_max(egui::pos2(0.0, 264.0), egui::pos2(36.0, 300.0))
        );
        bar.edge = PanelEdge::Right;
        assert_eq!(flares(&bar, side, tall, tall).1, [false, true, true, false]);
        // Not with room between it and the edge, nor drawn as islands.
        bar.edge = PanelEdge::Top;
        bar.margin = 6;
        assert!(flares(&bar, strip, whole, whole).0.is_empty());
        bar.margin = 0;
        bar.style = PanelStyle::Islands;
        assert!(flares(&bar, strip, whole, whole).0.is_empty());
    }

    #[test]
    fn a_panel_from_side_to_side_draws_its_curves_below_it() {
        let bar = PanelProfile {
            edge: PanelEdge::Top,
            height: 36,
            margin: 0,
            flare: 14,
            outline: 1,
            ..Default::default()
        };
        let deeper = overhang(&bar, None);
        assert_eq!(deeper, if cfg!(target_os = "macos") { 0 } else { 14 });
        if deeper == 0 {
            return;
        }
        let view = view(&windows_state(), "Monitor ACM2702 (1)").expect("the display");
        let system = SystemView::default();
        let context = egui::Context::default();
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1200.0, 36.0 + deeper as f32),
            )),
            ..Default::default()
        };
        let mut asked = Asked::default();
        let mut output = context.run_ui(input, |ui| {
            asked = draw(
                ui,
                &Shown {
                    bar: &bar,
                    shadow: None,
                    icon_tint: None,
                    view: &view,
                    accent: egui::Color32::from_rgb(64, 224, 208),
                    quiet: false,
                    notices: 0,
                    mode: "",
                    recording: false,
                    sharing: false,
                    privacy: None,
                    output: "Monitor ACM2702 (1)",
                    tray: &[],
                    system: &system,
                    keyboard: None,
                    extras: &Extras::default(),
                    slide: 0.0,
                    editing: false,
                    pins: &[],
                    order: &[],
                    pins_locked: false,
                    drop_over: None,
                    numbers: false,
                    keys: false,
                    lively: &Lively::default(),
                },
                None,
            );
        });
        output.textures_delta.clear();
        // The pointer reaches the panel, not its curves.
        assert_eq!(asked.reach[0].height(), 36.0);
        // Both curves drawn below it, at its two ends.
        let below: Vec<egui::Rect> = output
            .shapes
            .iter()
            .map(|clipped| clipped.shape.visual_bounding_rect())
            .filter(|bounds| bounds.is_positive() && bounds.bottom() > 40.0)
            .collect();
        assert!(below
            .iter()
            .any(|bounds| bounds.left() < 1.0 && bounds.right() <= 15.0));
        assert!(below
            .iter()
            .any(|bounds| bounds.right() > 1199.0 && bounds.left() >= 1185.0));
    }

    #[test]
    fn a_pill_is_filled_from_the_panels_colours_and_what_is_on_it_reads() {
        use gevrek_model::settings::{CapsuleFill, PanelCapsule};
        let bar = PanelProfile {
            background: (10, 10, 10),
            ..Default::default()
        };
        let ink = Ink {
            text: egui::Color32::from_rgb(230, 230, 230),
            accent: egui::Color32::from_rgb(250, 220, 60),
            upright: false,
            side: Default::default(),
            room: 100.0,
            face: None,
            size: 1.0,
            icon: None,
            peek: None,
            tint: None,
        };
        // Raised: the words, faint; the words as they are.
        let (fill, on) = capsule_colours(&bar, &PanelCapsule::default(), &ink);
        assert!(fill.a() < 60);
        assert_eq!(on.text, ink.text);
        // The panel's own colour, solid.
        let panel = PanelCapsule {
            fill: CapsuleFill::Panel,
            ..Default::default()
        };
        assert_eq!(
            capsule_colours(&bar, &panel, &ink).0,
            egui::Color32::from_rgb(10, 10, 10)
        );
        // On the (light) accent, dark words; on a dark colour of its own,
        // light ones; faint, the words as they are.
        let accent = PanelCapsule {
            fill: CapsuleFill::Accent,
            ..Default::default()
        };
        let (fill, on) = capsule_colours(&bar, &accent, &ink);
        assert_eq!(fill, ink.accent);
        assert!(theme::luminance(on.text) < 0.2);
        let own = PanelCapsule {
            colour: Some((20, 40, 120)),
            ..Default::default()
        };
        assert_eq!(
            capsule_colours(&bar, &own, &ink).1.text,
            egui::Color32::WHITE
        );
        let faint = PanelCapsule {
            opacity: 60,
            ..accent
        };
        assert_eq!(capsule_colours(&bar, &faint, &ink).1.text, ink.text);
    }

    #[test]
    fn each_module_that_shows_something_stands_on_a_pill() {
        use gevrek_model::settings::{CapsuleFill, PanelCapsule};
        let view = view(&windows_state(), "Monitor ACM2702 (1)").expect("the display");
        let system = SystemView::default();
        let context = egui::Context::default();
        // A clock, a module that shows nothing here, a gap.
        let mut bar = PanelProfile {
            edge: PanelEdge::Top,
            height: 36,
            fit: PanelFit::Content,
            left: vec![
                PanelModule::Clock,
                PanelModule::Other("nothing-here".to_string()),
                PanelModule::Spacer,
            ],
            centre: Vec::new(),
            right: Vec::new(),
            ..Default::default()
        };
        let accent = egui::Color32::from_rgb(64, 224, 208);
        let frame = |bar: &PanelProfile| {
            let mut asked = Asked::default();
            let mut shapes = Vec::new();
            // (Twice: a panel as wide as what it shows settles in one.)
            for _ in 0..2 {
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1200.0, 36.0),
                    )),
                    ..Default::default()
                };
                let mut output = context.run_ui(input, |ui| {
                    asked = draw(
                        ui,
                        &Shown {
                            bar,
                            shadow: None,
                            icon_tint: None,
                            view: &view,
                            accent,
                            quiet: false,
                            notices: 0,
                            mode: "",
                            recording: false,
                            sharing: false,
                            privacy: None,
                            output: "Monitor ACM2702 (1)",
                            tray: &[],
                            system: &system,
                            keyboard: None,
                            extras: &Extras::default(),
                            slide: 0.0,
                            editing: false,
                            pins: &[],
                            order: &[],
                            pins_locked: false,
                            drop_over: None,
                            numbers: false,
                            keys: false,
                            lively: &Lively::default(),
                        },
                        None,
                    );
                });
                output.textures_delta.clear();
                shapes = output.shapes;
            }
            // The rectangles filled with the accent, among all drawn.
            fn filled(shape: &egui::Shape, colour: egui::Color32, found: &mut Vec<egui::Rect>) {
                match shape {
                    egui::Shape::Vec(shapes) => {
                        for shape in shapes {
                            filled(shape, colour, found);
                        }
                    }
                    egui::Shape::Rect(rect) if rect.fill == colour => found.push(rect.rect),
                    _ => {}
                }
            }
            let mut pills = Vec::new();
            for clipped in &shapes {
                filled(&clipped.shape, accent, &mut pills);
            }
            (asked.reach[0].width(), pills)
        };
        let (bare, none) = frame(&bar);
        assert!(none.is_empty());
        bar.capsule = Some(PanelCapsule {
            fill: CapsuleFill::Accent,
            padding: 10,
            inset: 5,
            ..Default::default()
        });
        let (wider, pills) = frame(&bar);
        // One pill: the clock's; across the panel less the inset.
        assert_eq!(pills.len(), 1, "{pills:?}");
        assert_eq!(pills[0].top(), 5.0);
        assert_eq!(pills[0].height(), 26.0);
        // The panel is longer by the pill's room at both ends.
        assert!((wider - bare - 20.0).abs() < 0.6, "{bare} {wider}");
    }

    #[test]
    fn the_privacy_mark_says_who_uses_what_in_its_colours() {
        use gevrek_model::settings::PrivacyMark;
        use gevrek_system::privacy::InUse;
        let mark = PrivacyMark::default();
        let system = InUse {
            microphone: vec!["firefox".to_string()],
            camera: Vec::new(),
            screen: Vec::new(),
        };
        // Nothing in use: no signs, nothing to say.
        assert!(privacy_signs(&mark, &InUse::default()).is_empty());
        assert!(in_use_shown(&InUse::default(), false).is_empty());
        // gevrek's own sharing is the screen's, first.
        let shown = in_use_shown(&system, true);
        assert_eq!(shown.screen, [SHARED_BY_GEVREK]);
        let signs = privacy_signs(&mark, &shown);
        assert_eq!(
            signs.iter().map(|(_, _, what)| *what).collect::<Vec<_>>(),
            ["microphone", "screen"]
        );
        assert_eq!(signs[0].1, egui::Color32::from_rgb(245, 150, 40));
        assert_eq!(
            privacy_hint(&shown),
            "The microphone: firefox\nThe screen: shared through gevrek\nA press lists them."
        );
        // The menu has room for a heading, its lines and its button each.
        let alone = privacy_menu_size(&system);
        let more = privacy_menu_size(&shown);
        assert!(more.y > alone.y + 50.0, "{alone:?} {more:?}");
    }

    #[test]
    fn a_groups_modules_stand_together_where_its_first_stands() {
        use gevrek_model::settings::PanelGroup;
        use PanelModule::{Clock, Layout, Separator, Sound, Title};
        let mut bar = PanelProfile::default();
        let group = |names: &[&str]| PanelGroup {
            modules: names.iter().map(|name| name.to_string()).collect(),
            ..Default::default()
        };
        bar.groups = vec![group(&["clock", "layout"]), group(&["sound", "battery"])];
        // In the group's order, where the first of them on the side is;
        // one alone on this side is no group here.
        let side = [Title, Layout, Separator, Clock, Sound];
        assert_eq!(
            units_of(&bar, &side),
            [
                Unit::One(0),
                Unit::Group(0, vec![3, 1]),
                Unit::One(2),
                Unit::One(4)
            ]
        );
        assert_eq!(units_of(&bar, &[Separator]), [Unit::One(0)]);
    }

    #[test]
    fn a_group_stands_on_one_pill_its_own_or_the_panels() {
        use gevrek_model::settings::{CapsuleFill, PanelCapsule, PanelGroup};
        let accent = egui::Color32::from_rgb(64, 224, 208);
        let mut view = view(&windows_state(), "Monitor ACM2702 (1)").expect("the display");
        view.layout = "dwindle".to_string();
        let mut bar = PanelProfile {
            edge: PanelEdge::Top,
            height: 36,
            fit: PanelFit::Content,
            left: vec![PanelModule::Layout, PanelModule::Clock],
            centre: Vec::new(),
            right: Vec::new(),
            capsule: Some(PanelCapsule {
                fill: CapsuleFill::Accent,
                padding: 10,
                inset: 5,
                ..Default::default()
            }),
            ..Default::default()
        };
        let filled = |shapes: &[egui::Shape], colour: egui::Color32| -> Vec<egui::Rect> {
            shapes
                .iter()
                .filter_map(|shape| match shape {
                    egui::Shape::Rect(rect) if rect.fill == colour => Some(rect.rect),
                    _ => None,
                })
                .collect()
        };
        let (_, shapes) = drawn_with(&bar, &view, accent);
        let apart = filled(&shapes, accent);
        assert_eq!(apart.len(), 2, "a pill each: {apart:?}");
        bar.groups = vec![PanelGroup {
            modules: vec!["layout".to_string(), "clock".to_string()],
            ..Default::default()
        }];
        let (_, shapes) = drawn_with(&bar, &view, accent);
        let together = filled(&shapes, accent);
        assert_eq!(together.len(), 1, "one pill: {together:?}");
        // As long as the two and the room between them, less a pill's
        // room at the ends of one of them.
        let both = apart[0].width() + apart[1].width();
        assert!(
            together[0].width() > apart[0].width().max(apart[1].width()) + 10.0
                && together[0].width() < both,
            "{together:?} {apart:?}"
        );
        // Its own pill, in its own colour.
        let own = egui::Color32::from_rgb(10, 20, 30);
        bar.groups[0].capsule = Some(PanelCapsule {
            colour: Some((10, 20, 30)),
            ..Default::default()
        });
        let (_, shapes) = drawn_with(&bar, &view, accent);
        assert_eq!(filled(&shapes, own).len(), 1);
        assert!(filled(&shapes, accent).is_empty());
        // A panel without pills: its group has none either.
        bar.capsule = None;
        bar.groups[0].capsule = None;
        let (_, shapes) = drawn_with(&bar, &view, accent);
        assert!(filled(&shapes, accent).is_empty());
    }

    #[test]
    fn where_presses_go_through_the_pointer_reaches_what_it_shows_alone() {
        let accent = egui::Color32::from_rgb(64, 224, 208);
        let mut bar = PanelProfile {
            edge: PanelEdge::Top,
            height: 36,
            left: vec![PanelModule::Clock],
            centre: Vec::new(),
            right: vec![PanelModule::Clock],
            ..Default::default()
        };
        bar.right = vec![PanelModule::Layout];
        let (strip, _) = drawn_twice(&bar, accent);
        assert_eq!(strip.reach.len(), 1);
        bar.presses_through = true;
        let (through, _) = drawn_twice(&bar, accent);
        assert_eq!(through.reach.len(), 2, "{:?}", through.reach);
        assert!(through
            .reach
            .iter()
            .all(|part| part.width() < strip.reach[0].width() / 2.0));
    }

    /// A panel drawn twice (it settles), headless: what it asked and what
    /// it drew, every shape flattened.
    fn drawn_twice(bar: &PanelProfile, accent: egui::Color32) -> (Asked, Vec<egui::Shape>) {
        let view = view(&windows_state(), "Monitor ACM2702 (1)").expect("the display");
        drawn_with(bar, &view, accent)
    }

    /// As `drawn_twice`, with this view of the display.
    fn drawn_with(
        bar: &PanelProfile,
        view: &View,
        accent: egui::Color32,
    ) -> (Asked, Vec<egui::Shape>) {
        let context = egui::Context::default();
        let mut drawn = (Asked::default(), Vec::new());
        for _ in 0..2 {
            drawn = frame_of(&context, bar, view, accent, Vec::new(), None);
        }
        drawn
    }

    /// One frame of a panel in `context`, with these events, at `time`
    /// (seconds; none: egui's own), every shape drawn flattened.
    fn frame_of(
        context: &egui::Context,
        bar: &PanelProfile,
        view: &View,
        accent: egui::Color32,
        events: Vec<egui::Event>,
        time: Option<f64>,
    ) -> (Asked, Vec<egui::Shape>) {
        let system = SystemView::default();
        let mut asked = Asked::default();
        let shapes: Vec<egui::Shape>;
        {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1200.0, 36.0),
                )),
                events,
                time,
                ..Default::default()
            };
            let mut output = context.run_ui(input, |ui| {
                asked = draw(
                    ui,
                    &Shown {
                        bar,
                        shadow: None,
                        icon_tint: None,
                        view,
                        accent,
                        quiet: false,
                        notices: 0,
                        mode: "",
                        recording: false,
                        sharing: false,
                        privacy: None,
                        output: "Monitor ACM2702 (1)",
                        tray: &[],
                        system: &system,
                        keyboard: None,
                        extras: &Extras::default(),
                        slide: 0.0,
                        editing: false,
                        pins: &[],
                        order: &[],
                        pins_locked: false,
                        drop_over: None,
                        numbers: false,
                        keys: false,
                        lively: &Lively::default(),
                    },
                    None,
                );
            });
            output.textures_delta.clear();
            shapes = output
                .shapes
                .into_iter()
                .map(|clipped| clipped.shape)
                .collect();
        }
        fn flat(shape: egui::Shape, into: &mut Vec<egui::Shape>) {
            match shape {
                egui::Shape::Vec(shapes) => {
                    for shape in shapes {
                        flat(shape, into);
                    }
                }
                shape => into.push(shape),
            }
        }
        let mut all = Vec::new();
        for shape in shapes {
            flat(shape, &mut all);
        }
        (asked, all)
    }

    #[test]
    fn a_workspace_with_a_window_that_asks_for_attention_says_so() {
        let monitor = json!({"workspace": {"id": 1}, "workspaces": [
            {"id": 1, "name": "1", "detailed_windows": [{"window_id": 1, "title": "a"}]},
            {"id": 2, "name": "2", "detailed_windows": [{"window_id": 2, "title": "b", "is_urgent": true}]},
        ]});
        let found = view_at(&monitor, Some(0));
        assert_eq!(
            found.tabs.iter().map(|tab| tab.urgent).collect::<Vec<_>>(),
            vec![false, true]
        );
    }

    #[test]
    fn the_workspaces_are_drawn_in_the_style_asked() {
        use gevrek_model::settings::WorkspaceStyle;
        let accent = egui::Color32::from_rgb(64, 224, 208);
        let empty = egui::Color32::from_rgb(1, 2, 3);
        let urgent = egui::Color32::from_rgb(200, 10, 10);
        let mut view = view(&windows_state(), "Monitor ACM2702 (1)").expect("the display");
        let tab = |name: &str, shown: bool, windows: usize, urgent: bool| Tab {
            name: name.to_string(),
            label: name.to_string(),
            configured: true,
            shown,
            windows,
            urgent,
        };
        view.tabs = vec![
            tab("Web", true, 2, false),
            tab("Terminal", false, 1, true),
            tab("Mail", false, 0, false),
        ];
        let mut bar = PanelProfile {
            edge: PanelEdge::Top,
            height: 36,
            left: vec![PanelModule::Workspaces],
            centre: Vec::new(),
            right: Vec::new(),
            ..Default::default()
        };
        bar.workspaces.empty_colour = Some((1, 2, 3));
        bar.workspaces.urgent_colour = Some((200, 10, 10));
        let rects = |shapes: &[egui::Shape], colour: egui::Color32| -> Vec<egui::Rect> {
            shapes
                .iter()
                .filter_map(|shape| match shape {
                    egui::Shape::Rect(rect) if rect.fill == colour => Some(rect.rect),
                    _ => None,
                })
                .collect()
        };
        let words = |shapes: &[egui::Shape]| -> Vec<String> {
            shapes
                .iter()
                .filter_map(|shape| match shape {
                    egui::Shape::Text(text) => Some(text.galley.text().to_string()),
                    _ => None,
                })
                .collect()
        };
        // Tabs: the shown one on the accent, the names, no ground behind.
        let (_, shapes) = drawn_with(&bar, &view, accent);
        assert_eq!(rects(&shapes, accent).len(), 1);
        assert!(rects(&shapes, rgb_of(bar.text).gamma_multiply(0.06)).is_empty());
        for name in ["Web", "Terminal", "Mail"] {
            assert!(words(&shapes).contains(&name.to_string()), "{name}");
        }
        // (The one that asks for attention: its dot.)
        assert!(shapes.iter().any(|shape| matches!(shape,
            egui::Shape::Circle(circle) if circle.fill == urgent)));
        // Cut to three letters, words between them.
        bar.workspaces.label_length = 3;
        bar.workspaces.separator = Some("·".to_string());
        let (_, shapes) = drawn_with(&bar, &view, accent);
        let said = words(&shapes);
        assert!(said.contains(&"Ter".to_string()), "{said:?}");
        assert_eq!(said.iter().filter(|word| *word == "·").count(), 2);
        // Pills: no names; the shown one long, the others short; empty
        // and asking ones in their colours.
        bar.workspaces.style = WorkspaceStyle::Pills;
        let (_, shapes) = drawn_with(&bar, &view, accent);
        assert!(words(&shapes).is_empty());
        let long = rects(&shapes, accent);
        assert_eq!(long.len(), 1);
        assert_eq!((long[0].width(), long[0].height()), (26.0, 8.0));
        assert_eq!(rects(&shapes, empty)[0].width(), 10.0);
        assert_eq!(rects(&shapes, urgent).len(), 1);
        // Empty ones left out.
        bar.workspaces.hide_empty = true;
        let (_, shapes) = drawn_with(&bar, &view, accent);
        assert!(rects(&shapes, empty).is_empty());
        // Names alone: no ground, no fill; a line under the shown one.
        bar.workspaces.hide_empty = false;
        bar.workspaces.style = WorkspaceStyle::Minimal;
        let (_, shapes) = drawn_with(&bar, &view, accent);
        let line = rects(&shapes, accent);
        assert_eq!(line.len(), 1);
        assert_eq!(line[0].height(), 2.0);
        // Dots: the shown one a pill, the others dots.
        bar.workspaces.style = WorkspaceStyle::Focus;
        let (_, shapes) = drawn_with(&bar, &view, accent);
        assert_eq!(rects(&shapes, accent)[0].height(), 7.0);
        assert_eq!(rects(&shapes, empty)[0].width(), 7.0);
    }

    #[test]
    fn a_group_folds_into_its_first_and_opens_under_the_pointer() {
        let accent = egui::Color32::from_rgb(64, 224, 208);
        let mut view = view(&windows_state(), "Monitor ACM2702 (1)").expect("the display");
        view.layout = "dwindle".to_string();
        let mut bar = PanelProfile {
            edge: PanelEdge::Top,
            height: 36,
            fit: PanelFit::Content,
            left: vec![PanelModule::Layout, PanelModule::Clock],
            centre: Vec::new(),
            right: Vec::new(),
            layout_text: true,
            ..Default::default()
        };
        let (both, _) = drawn_with(&bar, &view, accent);
        let both = both.reach[0].width();
        bar.left = vec![PanelModule::Layout];
        let (alone, _) = drawn_with(&bar, &view, accent);
        let alone = alone.reach[0].width();
        bar.left = vec![PanelModule::Layout, PanelModule::Clock];
        bar.groups = vec![gevrek_model::settings::PanelGroup {
            modules: vec!["layout".to_string(), "clock".to_string()],
            fold: true,
            ..Default::default()
        }];
        // Folded: as long as its first alone.
        let context = egui::Context::default();
        let mut width = 0.0;
        for step in 0..3 {
            let (asked, _) = frame_of(
                &context,
                &bar,
                &view,
                accent,
                Vec::new(),
                Some(step as f64 * 0.1),
            );
            width = asked.reach[0].width();
        }
        assert!((width - alone).abs() < 0.6, "{width} {alone}");
        // The pointer on its first: it opens, all of it in a while.
        let left = alone_left(&context, &bar, &view, accent);
        let on = egui::Event::PointerMoved(egui::pos2(left + 12.0, 18.0));
        for step in 3..20 {
            let (asked, _) = frame_of(
                &context,
                &bar,
                &view,
                accent,
                vec![on.clone()],
                Some(step as f64 * 0.1),
            );
            width = asked.reach[0].width();
        }
        assert!((width - both).abs() < 0.6, "{width} {both}");
        // Gone from it: folded again.
        for step in 20..40 {
            let (asked, _) = frame_of(
                &context,
                &bar,
                &view,
                accent,
                vec![egui::Event::PointerGone],
                Some(step as f64 * 0.1),
            );
            width = asked.reach[0].width();
        }
        assert!((width - alone).abs() < 0.6, "{width} {alone}");

        // Peeking: its sign alone, its words out under the pointer.
        bar.groups.clear();
        bar.left = vec![PanelModule::Layout];
        bar.looks.insert(
            "layout".to_string(),
            gevrek_model::settings::ModuleLook {
                peek: true,
                ..Default::default()
            },
        );
        let context = egui::Context::default();
        let mut narrow = 0.0;
        for step in 0..3 {
            let (asked, _) = frame_of(
                &context,
                &bar,
                &view,
                accent,
                Vec::new(),
                Some(step as f64 * 0.1),
            );
            narrow = asked.reach[0].width();
        }
        assert!(narrow < alone - 20.0, "{narrow} {alone}");
        let left = alone_left(&context, &bar, &view, accent);
        let on = egui::Event::PointerMoved(egui::pos2(left + 12.0, 18.0));
        let mut wide = 0.0;
        for step in 3..20 {
            let (asked, _) = frame_of(
                &context,
                &bar,
                &view,
                accent,
                vec![on.clone()],
                Some(step as f64 * 0.1),
            );
            wide = asked.reach[0].width();
        }
        assert!((wide - alone).abs() < 0.6, "{wide} {alone}");
    }

    /// Where the panel's first module begins (the strip's start and the
    /// panel's room at its end).
    fn alone_left(
        context: &egui::Context,
        bar: &PanelProfile,
        view: &View,
        accent: egui::Color32,
    ) -> f32 {
        let (asked, _) = frame_of(context, bar, view, accent, Vec::new(), None);
        asked.reach[0].left() + bar.padding.min(60) as f32
    }

    #[test]
    fn presses_and_the_wheel_do_what_the_configuration_says() {
        use gevrek_model::command::DispatchCommand;
        use gevrek_model::settings::{PressAction, Presses};
        let accent = egui::Color32::from_rgb(200, 100, 50);
        let view = view(&windows_state(), "Monitor ACM2702 (1)").expect("the display");
        let start = |program: &str| {
            PressAction::Run(DispatchCommand::Exec {
                program: program.to_string(),
                args: Vec::new(),
            })
        };
        let json = |program: &str| {
            serde_json::to_string(start(program).command().expect("a command")).expect("JSON")
        };
        let mut bar = PanelProfile {
            left: vec![PanelModule::Layout],
            centre: Vec::new(),
            right: Vec::new(),
            ..PanelProfile::default()
        };
        bar.looks.insert(
            "layout".to_string(),
            gevrek_model::settings::ModuleLook {
                presses: Presses {
                    left: Some(start("left")),
                    wheel_up: Some(start("up")),
                    ..Default::default()
                },
                ..Default::default()
            },
        );
        bar.presses = Presses {
            right: Some(PressAction::Nothing),
            wheel_down: Some(start("down")),
            ..Default::default()
        };
        let context = egui::Context::default();
        let left = alone_left(&context, &bar, &view, accent);
        let on = egui::pos2(left + 12.0, 18.0);
        let ground = egui::pos2(left + 600.0, 18.0);
        let button = |at, button, pressed| egui::Event::PointerButton {
            pos: at,
            button,
            pressed,
            modifiers: Default::default(),
        };
        let wheel = |up: bool| egui::Event::MouseWheel {
            source: egui::MouseWheelSource::Wheel,
            unit: egui::MouseWheelUnit::Line,
            delta: egui::vec2(0.0, if up { 1.0 } else { -1.0 }),
            phase: egui::TouchPhase::Move,
            modifiers: Default::default(),
        };
        // What a press asks, three frames: over it, down, up.
        let press = |bar: &PanelProfile, at, which| {
            let mut last = Asked::default();
            for events in [
                vec![egui::Event::PointerMoved(at)],
                vec![button(at, which, true)],
                vec![button(at, which, false)],
            ] {
                last = frame_of(&context, bar, &view, accent, events, None).0;
            }
            last
        };
        // The layout's press: the command, not its menu.
        let asked = press(&bar, on, egui::PointerButton::Primary);
        assert_eq!(asked.run, vec![json("left")]);
        assert_eq!(asked.layout_menu, None);
        // The wheel over it: away, the command; towards, nothing it says
        // (the panel's own is not for what stands on it).
        frame_of(
            &context,
            &bar,
            &view,
            accent,
            vec![egui::Event::PointerMoved(on)],
            None,
        );
        let up = frame_of(&context, &bar, &view, accent, vec![wheel(true)], None).0;
        assert_eq!(up.run, vec![json("up")]);
        let down = frame_of(&context, &bar, &view, accent, vec![wheel(false)], None).0;
        assert!(down.run.is_empty(), "{:?}", down.run);
        assert_eq!(down.show, None);
        // Where nothing stands: its other button does nothing, not the
        // menu; the wheel towards the user, the command.
        let asked = press(&bar, ground, egui::PointerButton::Secondary);
        assert_eq!(asked.panel_menu, None);
        assert!(asked.run.is_empty());
        let down = frame_of(&context, &bar, &view, accent, vec![wheel(false)], None).0;
        assert_eq!(down.run, vec![json("down")]);
        // Said of nothing: as before.
        bar.presses = Presses::default();
        let asked = press(&bar, ground, egui::PointerButton::Secondary);
        assert!(asked.panel_menu.is_some());
    }

    #[test]
    fn programs_icons_are_drawn_in_one_colour_where_asked() {
        // Grey, light where they were light, as see-through as they were.
        let grey = greyed(&[255, 0, 0, 200, 0, 0, 0, 255, 255, 255, 255, 10]);
        assert_eq!(&grey[0..3], &[grey[0]; 3]);
        assert_eq!(grey[3], 200);
        assert_eq!(&grey[4..8], &[85, 85, 85, 255]);
        assert_eq!(&grey[8..12], &[255, 255, 255, 10]);
        // Drawn with the colour, or as they are.
        let mut ink = Ink {
            text: egui::Color32::WHITE,
            accent: egui::Color32::RED,
            upright: false,
            side: Default::default(),
            room: 100.0,
            face: None,
            size: 1.0,
            icon: None,
            peek: None,
            tint: None,
        };
        assert_eq!(tinted(&ink, egui::Color32::WHITE), egui::Color32::WHITE);
        ink.tint = Some(egui::Color32::from_rgb(200, 100, 50));
        assert_eq!(
            tinted(&ink, egui::Color32::WHITE),
            egui::Color32::from_rgb(200, 100, 50)
        );
    }

    #[test]
    fn a_panel_slides_at_the_speed_asked() {
        let start = std::time::Instant::now();
        let mut hiding = Hiding {
            speed: Some(200),
            ..Hiding::default()
        };
        // (Asked to go: after the wait, it slides.)
        let gone = start + HIDE_AFTER;
        hiding.step(
            gevrek_model::settings::PanelHide::Always,
            false,
            false,
            false,
            start,
        );
        hiding.step(
            gevrek_model::settings::PanelHide::Always,
            false,
            false,
            false,
            gone,
        );
        // At twice the speed it is all the way out in half the time.
        let half = gone + SLIDE / 2;
        assert!(
            (hiding.slide(half) - 1.0).abs() < 0.01,
            "{}",
            hiding.slide(half)
        );
    }

    #[test]
    fn a_module_has_a_look_of_its_own_over_the_panels() {
        use gevrek_model::settings::{CapsuleFill, ModuleLook, PanelCapsule};
        assert_eq!(PanelModule::Clock.key(), "clock");
        assert_eq!(PanelModule::ControlCentre.key(), "control_centre");
        assert_eq!(PanelModule::Other("weather".to_string()).key(), "weather");
        let ink = Ink {
            text: egui::Color32::WHITE,
            accent: egui::Color32::RED,
            upright: false,
            side: Default::default(),
            room: 100.0,
            face: None,
            size: 1.0,
            icon: None,
            peek: None,
            tint: None,
        };
        let look = ModuleLook {
            size: 150,
            colour: Some((1, 2, 3)),
            icon_colour: Some((4, 5, 6)),
            ..Default::default()
        };
        let context = egui::Context::default();
        let own = ink.with_look(&context, Some(&look));
        assert_eq!(own.size, 1.5);
        assert_eq!(own.text, egui::Color32::from_rgb(1, 2, 3));
        assert_eq!(own.icon, Some(egui::Color32::from_rgb(4, 5, 6)));
        assert_eq!(own.accent, egui::Color32::RED);
        assert_eq!(own.font(12.0).size, 18.0);
        assert_eq!(ink.with_look(&context, None).size, 1.0);
        // (Of the panel's, which may be another than the usual.)
        let small = Ink { size: 0.5, ..ink };
        assert_eq!(small.with_look(&context, Some(&look)).size, 0.75);

        let accent = egui::Color32::from_rgb(64, 224, 208);
        let mut bar = PanelProfile {
            edge: PanelEdge::Top,
            height: 36,
            fit: PanelFit::Content,
            left: vec![PanelModule::Clock],
            centre: Vec::new(),
            right: Vec::new(),
            ..Default::default()
        };
        let (plain, _) = drawn_twice(&bar, accent);
        // Larger: longer, and in its own colour.
        bar.looks.insert("clock".to_string(), look);
        let (larger, shapes) = drawn_twice(&bar, accent);
        assert!(larger.reach[0].width() > plain.reach[0].width() + 10.0);
        let coloured = shapes.iter().any(|shape| match shape {
            egui::Shape::Text(text) => {
                text.fallback_color == egui::Color32::from_rgb(1, 2, 3)
                    || text
                        .galley
                        .job
                        .sections
                        .iter()
                        .any(|section| section.format.color == egui::Color32::from_rgb(1, 2, 3))
            }
            _ => false,
        });
        assert!(coloured, "the clock is in its own colour");

        // The panel's pills: the clock's own, or none.
        let pill = |shapes: &[egui::Shape], colour: egui::Color32| {
            shapes
                .iter()
                .filter(|shape| matches!(shape, egui::Shape::Rect(rect) if rect.fill == colour))
                .count()
        };
        bar.capsule = Some(PanelCapsule {
            fill: CapsuleFill::Text,
            ..Default::default()
        });
        bar.looks.insert(
            "clock".to_string(),
            ModuleLook {
                capsule: Some(PanelCapsule {
                    fill: CapsuleFill::Accent,
                    ..Default::default()
                }),
                ..Default::default()
            },
        );
        let (_, shapes) = drawn_twice(&bar, accent);
        assert_eq!(pill(&shapes, accent), 1);
        bar.looks.insert(
            "clock".to_string(),
            ModuleLook {
                no_capsule: true,
                ..Default::default()
            },
        );
        let (_, shapes) = drawn_twice(&bar, accent);
        assert_eq!(pill(&shapes, accent), 0);
        assert_eq!(pill(&shapes, rgb_of(bar.text)), 0);
    }

    fn rgb_of((red, green, blue): (u8, u8, u8)) -> egui::Color32 {
        egui::Color32::from_rgb(red, green, blue)
    }

    #[test]
    fn the_layout_is_its_sign_alone_unless_its_name_is_wanted() {
        let accent = egui::Color32::from_rgb(64, 224, 208);
        let mut view = view(&windows_state(), "Monitor ACM2702 (1)").expect("the display");
        view.layout = "dwindle".to_string();
        let mut bar = PanelProfile {
            left: vec![PanelModule::Layout],
            centre: Vec::new(),
            right: Vec::new(),
            ..Default::default()
        };
        let words = |bar: &PanelProfile| {
            let (_, shapes) = drawn_with(bar, &view, accent);
            shapes
                .iter()
                .filter(|shape| matches!(shape, egui::Shape::Text(_)))
                .count()
        };
        assert_eq!(words(&bar), 0);
        bar.layout_text = true;
        assert_eq!(words(&bar), 1);
    }

    #[test]
    fn a_module_is_written_in_the_font_and_the_size_it_is_given() {
        use gevrek_model::settings::ModuleLook;
        let Some(font) = gevrek_ui::fonts::families().first() else {
            eprintln!("the system has no fonts: nothing to write in");
            return;
        };
        let accent = egui::Color32::from_rgb(64, 224, 208);
        let mut view = view(&windows_state(), "Monitor ACM2702 (1)").expect("the display");
        view.tabs.truncate(1);
        view.tabs[0].label = "Web".to_string();
        let mut bar = PanelProfile {
            left: vec![PanelModule::Workspaces],
            centre: Vec::new(),
            right: vec![PanelModule::Clock],
            text_size: 120,
            ..Default::default()
        };
        let look = |font: &str| ModuleLook {
            font: font.to_string(),
            size: 150,
            ..Default::default()
        };
        let fonts = |bar: &PanelProfile| -> Vec<(bool, egui::FontId)> {
            let (_, shapes) = drawn_with(bar, &view, accent);
            shapes
                .iter()
                .filter_map(|shape| match shape {
                    egui::Shape::Text(text) => Some((
                        text.galley.text() == "Web",
                        text.galley.job.sections[0].format.font_id.clone(),
                    )),
                    _ => None,
                })
                .collect()
        };
        bar.looks
            .insert("workspaces".to_string(), look(&font.family));
        let drawn = fonts(&bar);
        assert_eq!(drawn.len(), 2, "{drawn:?}");
        for (workspace, id) in drawn {
            if workspace {
                assert_eq!(id.family, font.egui_family());
                assert!((id.size - 12.5 * 1.2 * 1.5).abs() < 0.01, "{id:?}");
            } else {
                assert_eq!(id.family, egui::FontFamily::Proportional);
                assert!((id.size - 12.5 * 1.2).abs() < 0.01, "{id:?}");
            }
        }
        // A font the system does not have: the panel's.
        bar.looks
            .insert("workspaces".to_string(), look("No Such Font At All"));
        assert!(fonts(&bar)
            .iter()
            .all(|(_, id)| id.family == egui::FontFamily::Proportional));
    }

    #[test]
    fn a_panels_shadow_lies_beyond_it_where_the_pointer_does_not_reach() {
        use gevrek_model::settings::{ShadowDirection, ShellShadow};
        let shadow = ShellShadow::default();
        let mut bar = PanelProfile {
            edge: PanelEdge::Top,
            height: 36,
            ..Default::default()
        };
        // No shadow asked: the surface is the panel.
        assert_eq!(overhang(&bar, Some(&shadow)), 0);
        bar.shadow = true;
        bar.outline = 2;
        let deeper = overhang(&bar, Some(&shadow));
        assert!(!cfg!(target_os = "macos") || deeper == 0);
        if cfg!(target_os = "macos") {
            return;
        }
        // Its size and how far it lies, as far as it can reach.
        assert_eq!(deeper, shadow.reach());
        assert!(deeper >= shadow.size);
        assert_eq!(overhang(&bar, None), 0);
        let none = ShellShadow {
            strength: 0,
            ..ShellShadow::default()
        };
        assert_eq!(overhang(&bar, Some(&none)), 0);
        let round = ShellShadow {
            direction: ShadowDirection::Centre,
            ..ShellShadow::default()
        };
        assert_eq!(round.offset(), (0.0, 0.0));
        // The surface is deeper than the panel; what is drawn and reached
        // is the panel's own 36 points at the top.
        let view = view(&windows_state(), "Monitor ACM2702 (1)").expect("the display");
        let system = SystemView::default();
        let context = egui::Context::default();
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1200.0, 36.0 + deeper as f32),
            )),
            ..Default::default()
        };
        let mut asked = Asked::default();
        let mut output = context.run_ui(input, |ui| {
            asked = draw(
                ui,
                &Shown {
                    bar: &bar,
                    shadow: Some(&shadow),
                    icon_tint: None,
                    view: &view,
                    accent: egui::Color32::from_rgb(64, 224, 208),
                    quiet: false,
                    notices: 0,
                    mode: "",
                    recording: false,
                    sharing: false,
                    privacy: None,
                    output: "Monitor ACM2702 (1)",
                    tray: &[],
                    system: &system,
                    keyboard: None,
                    extras: &Extras::default(),
                    slide: 0.0,
                    editing: false,
                    pins: &[],
                    order: &[],
                    pins_locked: false,
                    drop_over: None,
                    numbers: false,
                    keys: false,
                    lively: &Lively::default(),
                },
                None,
            );
        });
        output.textures_delta.clear();
        assert_eq!(asked.reach.len(), 1);
        assert_eq!(asked.reach[0].top(), 0.0);
        assert_eq!(asked.reach[0].height(), 36.0);
        // Something is drawn below the panel: its shadow.
        let below = output.shapes.iter().any(|clipped| {
            let bounds = clipped.shape.visual_bounding_rect();
            bounds.is_positive() && bounds.bottom() > 36.5
        });
        assert!(below, "the shadow is drawn beyond the panel");
        // The geometry says so: the surface is made anew for it.
        assert_eq!(geometry(&bar, Some(&shadow)).4, deeper);
        // And the line around it.
        assert!(outline_of(&bar, egui::Color32::WHITE).is_some());
        bar.outline = 0;
        assert!(outline_of(&bar, egui::Color32::WHITE).is_none());
    }

    #[test]
    fn the_signs_for_the_sound_and_the_battery_follow_their_state() {
        use gevrek_system::status::Battery;
        assert_eq!(sound_icon(80, true), icons::SPEAKER_X);
        assert_eq!(sound_icon(0, false), icons::SPEAKER_NONE);
        assert_eq!(sound_icon(30, false), icons::SPEAKER_LOW);
        assert_eq!(sound_icon(80, false), icons::SPEAKER_HIGH);
        let at = |percent, charging| battery_icon(Battery { percent, charging });
        assert_eq!(at(5, false), icons::BATTERY_EMPTY);
        assert_eq!(at(50, false), icons::BATTERY_MEDIUM);
        assert_eq!(at(95, false), icons::BATTERY_FULL);
        assert_eq!(at(5, true), icons::BATTERY_CHARGING);
    }

    #[test]
    fn a_name_is_made_short_for_a_narrow_place() {
        for (name, short) in [
            ("1", "1"),
            ("12", "12"),
            ("1234", "123"),
            ("Web", "We"),
            ("mail", "Ma"),
            ("saturn w", "Sa"),
            ("x", "X"),
            (" 3 ", "3"),
            ("çay", "Ça"),
            ("", ""),
        ] {
            assert_eq!(short_name(name), short, "{name}");
        }
    }

    /// Down a side, what stands at the panel's start and what stands at
    /// its end do not lie on each other, however many windows the
    /// taskbar has (they did: the taskbar went on under the clock); and
    /// what is at the end is in its order from the top.
    #[test]
    fn a_panel_goes_out_of_sight_a_while_after_nothing_holds_it() {
        use gevrek_model::settings::PanelHide;
        let start = std::time::Instant::now();
        let after = |millis: u64| start + std::time::Duration::from_millis(millis);
        // (Nothing moves here: it is there or not. Its slide is below.)
        let mut never = Hiding::default();
        assert_eq!(
            never.step(PanelHide::Never, true, false, true, start),
            (true, None)
        );
        // Always: in sight for a while, then gone, and back while the
        // pointer is on it or a menu of its is open.
        let mut hiding = Hiding::default();
        let (shown, again) = hiding.step(PanelHide::Always, false, false, true, start);
        assert!(shown);
        assert_eq!(again, Some(HIDE_AFTER));
        let (shown, again) = hiding.step(PanelHide::Always, false, false, true, after(300));
        assert!(shown && again == Some(HIDE_AFTER - std::time::Duration::from_millis(300)));
        assert_eq!(
            hiding.step(PanelHide::Always, false, false, true, after(700)),
            (false, None)
        );
        assert!(hiding.hidden);
        assert_eq!(hiding.slide(after(700)), 1.0);
        assert_eq!(
            hiding.step(PanelHide::Always, false, true, true, after(900)),
            (true, None)
        );
        assert!(!hiding.hidden);
        assert_eq!(hiding.slide(after(900)), 0.0);
        // (The while begins anew when it is let go.)
        let (shown, _) = hiding.step(PanelHide::Always, false, false, true, after(1000));
        assert!(shown);
        let (shown, _) = hiding.step(PanelHide::Always, false, false, true, after(1600));
        assert!(shown);
        assert_eq!(
            hiding.step(PanelHide::Always, false, false, true, after(1700)),
            (false, None)
        );
        // While covered only: in sight when nothing lies on it.
        let mut covered_only = Hiding::default();
        assert_eq!(
            covered_only.step(PanelHide::Covered, false, false, true, start),
            (true, None)
        );
        let (shown, again) = covered_only.step(PanelHide::Covered, true, false, true, after(10));
        assert!(shown && again.is_some());
        assert_eq!(
            covered_only.step(PanelHide::Covered, true, false, true, after(800)),
            (false, None)
        );
        assert_eq!(
            covered_only.step(PanelHide::Covered, false, false, true, after(900)),
            (true, None)
        );
    }

    #[test]
    fn a_panel_slides_out_of_sight_and_back_from_where_it_is() {
        use gevrek_model::settings::PanelHide;
        let start = std::time::Instant::now();
        let after = |millis: u64| start + std::time::Duration::from_millis(millis);
        let mut hiding = Hiding::default();
        // In its place while it waits to go.
        assert!(hiding.step(PanelHide::Always, false, false, false, start).0);
        assert_eq!(hiding.slide(after(300)), 0.0);
        // The wait is over: it slides, in sight until it is out.
        // (Drawn at the display's own pace meanwhile.)
        let (shown, again) = hiding.step(PanelHide::Always, false, false, false, after(700));
        assert!(shown && again == Some(std::time::Duration::ZERO));
        assert_eq!(hiding.slide(after(700)), 0.0);
        let half = hiding.slide(after(780));
        assert!((half - 0.5).abs() < 0.01, "{half}");
        assert!(
            hiding
                .step(PanelHide::Always, false, false, false, after(780))
                .0
        );
        assert!(!hiding.hidden);
        assert_eq!(
            hiding.step(
                gevrek_model::settings::PanelHide::Always,
                false,
                false,
                false,
                after(860)
            ),
            (false, None)
        );
        assert!(hiding.hidden);
        assert_eq!(hiding.slide(after(900)), 1.0);
        // The pointer comes: it slides back, from all the way out.
        let (shown, again) = hiding.step(PanelHide::Always, false, true, false, after(1000));
        assert!(shown && again.is_some() && !hiding.hidden);
        assert_eq!(hiding.slide(after(1000)), 1.0);
        let half = hiding.slide(after(1080));
        assert!((half - 0.5).abs() < 0.01, "{half}");
        // Back in its place: nothing more to look at by the clock.
        assert_eq!(
            hiding.step(PanelHide::Always, false, true, false, after(1160)),
            (true, None)
        );
        assert_eq!(hiding.slide(after(1200)), 0.0);
        // Turned round half way out: back from there, not from the end.
        hiding.step(
            gevrek_model::settings::PanelHide::Always,
            false,
            false,
            false,
            after(2000),
        );
        hiding.step(
            gevrek_model::settings::PanelHide::Always,
            false,
            false,
            false,
            after(2700),
        );
        assert!(
            hiding
                .step(PanelHide::Always, false, false, false, after(2740))
                .0
        );
        let out = hiding.slide(after(2740));
        assert!((out - 0.25).abs() < 0.01, "{out}");
        hiding.step(PanelHide::Always, false, true, false, after(2740));
        let back = hiding.slide(after(2740));
        assert!((back - 0.25).abs() < 0.01, "{back}");
        assert!(hiding.slide(after(2760)) < back);
        // A slide is slow at its ends, and ends where it ends.
        assert_eq!(eased(0.0), 0.0);
        assert_eq!(eased(1.0), 1.0);
        assert!(eased(0.1) < 0.1 && eased(0.9) > 0.9);
    }

    #[test]
    fn what_is_left_of_a_hidden_panel_is_a_strip_at_its_displays_edge() {
        let whole = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 36.0));
        assert_eq!(
            hidden_reach(whole, PanelEdge::Top),
            egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 3.0))
        );
        assert_eq!(hidden_reach(whole, PanelEdge::Bottom).top(), 33.0);
        let side = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(40.0, 900.0));
        assert_eq!(hidden_reach(side, PanelEdge::Left).width(), 3.0);
        assert_eq!(hidden_reach(side, PanelEdge::Right).left(), 37.0);
        // A window's place, in the pixels of the screen.
        assert_eq!(
            hidden_place((100, 0, 800, 36), PanelEdge::Top, 3),
            (100, 0, 800, 3)
        );
        assert_eq!(
            hidden_place((100, 1044, 800, 36), PanelEdge::Bottom, 3),
            (100, 1077, 800, 3)
        );
        assert_eq!(
            hidden_place((0, 0, 40, 900), PanelEdge::Left, 3),
            (0, 0, 3, 900)
        );
        assert_eq!(
            hidden_place((1880, 0, 40, 900), PanelEdge::Right, 3),
            (1917, 0, 3, 900)
        );
        // A panel that hides stands at the display's edge and keeps no room.
        let mut bar = PanelProfile::default();
        assert_eq!(geometry(&bar, None), (PanelEdge::Top, 36, 6, false, 0));
        bar.hide = gevrek_model::settings::PanelHide::Always;
        assert_eq!(geometry(&bar, None), (PanelEdge::Top, 36, 0, true, 0));
    }

    #[test]
    fn a_panel_is_covered_by_a_window_that_lies_where_it_stands() {
        let window = |x: f64, y: f64, minimized: bool, border: bool| {
            json!({
                "window_id": 1, "position": {"x": x, "y": y},
                "size": {"width": 600, "height": 400},
                "is_minimized": minimized, "is_border_window": border
            })
        };
        let state = |windows: Vec<Value>| json!({"monitors": [{"name": "Monitor A", "workspace": {"detailed_windows": windows}}]});
        let bar = (0, 0, 1920, 36);
        assert!(!covered(&state(vec![]), "Monitor A", bar));
        // One that hides for any window regards where it is as little as
        // one that never hides.
        let hides = |windows, hide| in_the_way(&state(windows), "Monitor A", bar, hide);
        use gevrek_model::settings::PanelHide;
        let away = || {
            vec![serde_json::json!({"position": {"x": 500, "y": 500},
                "size": {"width": 90, "height": 90}})]
        };
        assert!(!hides(vec![], PanelHide::Occupied));
        assert!(hides(away(), PanelHide::Occupied));
        assert!(!hides(away(), PanelHide::Covered));
        assert!(!hides(away(), PanelHide::Always));
        assert!(!covered(
            &state(vec![window(100.0, 40.0, false, false)]),
            "Monitor A",
            bar
        ));
        assert!(covered(
            &state(vec![window(100.0, 20.0, false, false)]),
            "Monitor A",
            bar
        ));
        // Not by one that is minimized, nor by a border, nor on another display.
        assert!(!covered(
            &state(vec![window(100.0, 20.0, true, false)]),
            "Monitor A",
            bar
        ));
        assert!(!covered(
            &state(vec![window(100.0, 20.0, false, true)]),
            "Monitor A",
            bar
        ));
        assert!(!covered(
            &state(vec![window(100.0, 20.0, false, false)]),
            "Monitor B",
            bar
        ));
    }

    #[test]
    fn a_panel_stands_as_it_will_from_its_first_frame() {
        use gevrek_model::settings::{PanelEdge, PanelFit, PanelStyle};
        let mut view = view(&windows_state(), "Monitor ACM2702 (1)").expect("the display");
        view.title = "a window with a title of some length".to_string();
        view.tasks = many_tasks(9);
        // (Each group on a piece of its own, so that where each stands
        // is told.)
        let panel = |edge: PanelEdge, fit: PanelFit, tasks_in: usize| {
            let mut sides = [
                vec![PanelModule::Launcher, PanelModule::Workspaces],
                vec![PanelModule::Title],
                vec![PanelModule::Sound, PanelModule::Clock],
            ];
            if tasks_in < 3 {
                sides[tasks_in].push(PanelModule::Taskbar);
            }
            let [left, centre, right] = sides;
            PanelProfile {
                edge,
                fit,
                style: PanelStyle::Islands,
                height: 40,
                left,
                centre,
                right,
                ..Default::default()
            }
        };
        for edge in [PanelEdge::Top, PanelEdge::Left] {
            let size = if edge.is_upright() {
                egui::vec2(40.0, 1400.0)
            } else {
                egui::vec2(1800.0, 40.0)
            };
            for fit in [PanelFit::Full, PanelFit::Content] {
                // (A taskbar at the left, in the middle, at the right,
                // and none.)
                for tasks_in in 0..4 {
                    let bar = panel(edge, fit, tasks_in);
                    let first = panel_drawn(&bar, &view, size, 1, None).reach;
                    let settled = panel_drawn(&bar, &view, size, 6, None).reach;
                    assert!(!first.is_empty(), "{edge:?} {fit:?} {tasks_in}");
                    assert_eq!(first.len(), settled.len(), "{edge:?} {fit:?} {tasks_in}");
                    for (one, other) in first.iter().zip(&settled) {
                        assert!(
                            (one.min - other.min).length() < 0.6
                                && (one.max - other.max).length() < 0.6,
                            "{edge:?} {fit:?}, the taskbar in {tasks_in}: {first:?} in the first frame, {settled:?} in the sixth"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn what_both_systems_do_for_a_panel_is_decided_in_one_place() {
        // What is soft behind a panel: only where it says so, is not
        // solid, and it can be done.
        let reach = [egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(800.0, 36.0),
        )];
        let mut bar = PanelProfile::default();
        assert!(soft_parts(&bar, &reach, true).is_empty());
        bar.blur = true;
        assert_eq!(soft_parts(&bar, &reach, true).len(), 1);
        assert_eq!(soft_parts(&bar, &reach, true)[0].radius, 10.0);
        assert!(soft_parts(&bar, &reach, false).is_empty());
        bar.opacity = 255;
        assert!(soft_parts(&bar, &reach, true).is_empty());
        // The order after a button was put down: this panel's, then
        // what the order had of the others.
        assert_eq!(
            order_after(&[9, 1, 8, 2], &[1, 2, 3], 3, 1),
            [3, 1, 2, 9, 8]
        );
        // A window closed is a command; nothing asked is nothing done.
        let mut sent = Vec::new();
        carry_out(&Asked::default(), &bar, |command| sent.push(command));
        assert!(sent.is_empty());
        let asked = Asked {
            close_window: Some(7),
            ..Asked::default()
        };
        carry_out(&asked, &bar, |command| sent.push(command));
        assert_eq!(sent, [close_window(7)]);
        // The thread for the later modules: started for what the panels
        // show, left alone while they show the same.
        assert_eq!(extras_to_watch(std::slice::from_ref(&bar), None), None);
        bar.right.push(PanelModule::Load);
        let wanted = extras_to_watch(std::slice::from_ref(&bar), None).expect("to be started");
        assert!(wanted.load);
        let running = crate::extras::watch(wanted, |_| {}).expect("started");
        assert_eq!(
            extras_to_watch(std::slice::from_ref(&bar), Some(&running)),
            None
        );
        bar.right.clear();
        assert!(extras_to_watch(&[bar], Some(&running)).is_some_and(|wanted| wanted.is_nothing()));
    }

    #[test]
    fn the_buttons_of_the_taskbar_stand_in_the_order_they_were_put_in() {
        let tasks = || many_tasks(5);
        let ids = |tasks: &[Task]| tasks.iter().map(|task| task.id).collect::<Vec<_>>();
        let came = ids(&tasks());
        // No order of the person's: as they came.
        assert_eq!(ids(&in_order(tasks(), &[])), came);
        // The fourth put down on the second: it stands there, and the
        // second and third move one place on.
        let order = reordered(&came, came[3], came[1]);
        assert_eq!(order, [came[0], came[3], came[1], came[2], came[4]]);
        assert_eq!(ids(&in_order(tasks(), &order)), order);
        // The first put down on the last: it stands last.
        let order = reordered(&came, came[0], came[4]);
        assert_eq!(order, [came[1], came[2], came[3], came[4], came[0]]);
        // A window that is not there moves nothing.
        assert_eq!(reordered(&came, 999, came[1]), came);
        assert_eq!(reordered(&came, came[1], 999), came);
        // A window that opened after the order was made stands after
        // those the order names; one that closed is no gap.
        let old = [came[2], 777, came[0]];
        assert_eq!(
            ids(&in_order(tasks(), &old)),
            [came[2], came[0], came[1], came[3], came[4]]
        );
    }

    #[test]
    fn the_command_that_closes_a_window_is_one_the_model_reads() {
        use gevrek_model::command::{DispatchCommand, WindowSelector};
        let command: DispatchCommand = serde_json::from_str(&close_window(42)).expect("a command");
        assert_eq!(
            command,
            DispatchCommand::CloseWindow {
                selector: WindowSelector::Handle(42)
            }
        );
    }

    #[test]
    fn what_is_playing_is_written_on_one_line_and_cut_where_it_is_long() {
        assert_eq!(media_words("A Song  ·  Somebody", 36), "A Song · Somebody");
        // A name with breaks in it is one line all the same.
        assert_eq!(
            media_words("Final release of the year!\r\n\nPatspac", 36),
            "Final release of the year! Patspac"
        );
        // A long one ends in "…", with no space before it.
        assert_eq!(media_words("one two three four", 9), "one two…");
        assert_eq!(media_words(&"ü".repeat(50), 36).chars().count(), 36);
    }

    #[test]
    fn the_later_modules_show_what_is_known_and_nothing_where_nothing_is() {
        use gevrek_model::settings::{CustomModule, PanelStyle};
        let view = view(&windows_state(), "Monitor ACM2702 (1)").expect("the display");
        let system = SystemView::default();
        // (Each module on a piece of its own: which of them are there.)
        let drawn = |bar: &PanelProfile, extras: &Extras| -> (usize, Asked) {
            let context = egui::Context::default();
            let mut asked = Asked::default();
            for _ in 0..4 {
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1200.0, 36.0),
                    )),
                    ..Default::default()
                };
                let mut output = context.run_ui(input, |ui| {
                    asked = draw(
                        ui,
                        &Shown {
                            bar,
                            shadow: None,
                            icon_tint: None,
                            view: &view,
                            accent: egui::Color32::from_rgb(64, 224, 208),
                            quiet: false,
                            notices: 0,
                            mode: "",
                            recording: false,
                            sharing: false,
                            privacy: None,
                            output: "Monitor ACM2702 (1)",
                            tray: &[],
                            system: &system,
                            keyboard: None,
                            extras,
                            slide: 0.0,
                            editing: false,
                            pins: &[],
                            order: &[],
                            pins_locked: false,
                            drop_over: None,
                            numbers: false,
                            keys: false,
                            lively: &Lively::default(),
                        },
                        None,
                    );
                });
                output.textures_delta.clear();
            }
            (asked.reach.len(), asked)
        };
        let mut bar = PanelProfile {
            style: PanelStyle::Islands,
            left: vec![PanelModule::Load, PanelModule::Gpu],
            centre: vec![PanelModule::Media],
            right: vec![PanelModule::Custom],
            ..Default::default()
        };
        // Nothing known, and no words of its own: nothing stands there.
        assert_eq!(drawn(&bar, &Extras::default()).0, 0);
        // Its own words stand without anything being known.
        bar.custom = CustomModule {
            text: "hello".to_string(),
            ..CustomModule::default()
        };
        assert_eq!(drawn(&bar, &Extras::default()).0, 1);
        // All three, and what a program wrote in place of the words.
        let extras = Extras {
            load: Some(gevrek_system::status::Load {
                processor: 12,
                memory: 48,
            }),
            gpu: Some(gevrek_system::gpu::Gpu {
                busy: 37,
                memory: Some(31),
                temperature: Some(61),
            }),
            playing: Some(("A piece — by someone".to_string(), true)),
            custom: [("custom".to_string(), "21 °C".to_string().into())].into(),
            remote: 0,
            programs: Vec::new(),
        };
        let (pieces, asked) = drawn(&bar, &extras);
        assert_eq!(pieces, 3);
        assert!(asked.media.is_none() && asked.custom_pressed.is_none());

        // A copy of it, alone at the right (each side a piece): with
        // nothing of its own to say, the panel's words; with words of its
        // own, those. One of a module this version does not know is not
        // drawn.
        bar.custom = CustomModule::default();
        bar.left.clear();
        bar.centre.clear();
        bar.right = vec![PanelModule::Other("nothing#2".to_string())];
        assert_eq!(drawn(&bar, &Extras::default()).0, 0);
        bar.right = vec![PanelModule::Custom.copy_named("weather")];
        assert_eq!(drawn(&bar, &Extras::default()).0, 0, "nothing to say");
        bar.copies.insert(
            "custom#weather".to_string(),
            gevrek_model::settings::ModuleCopy {
                custom: Some(CustomModule {
                    text: "rain".to_string(),
                    ..CustomModule::default()
                }),
                ..Default::default()
            },
        );
        assert_eq!(drawn(&bar, &Extras::default()).0, 1);
        // What its own program wrote, not the panel's `custom`'s.
        bar.copies.clear();
        let theirs = Extras {
            custom: [("custom".to_string(), "21 °C".to_string().into())].into(),
            ..Extras::default()
        };
        assert_eq!(drawn(&bar, &theirs).0, 0);
        let its_own = Extras {
            custom: [("custom#weather".to_string(), "rain".to_string().into())].into(),
            ..Extras::default()
        };
        assert_eq!(drawn(&bar, &its_own).0, 1);
    }

    #[test]
    fn what_a_copys_program_wrote_is_its_own() {
        let written: std::collections::HashMap<String, crate::live::Said> = [
            (custom_key("main", "custom"), "21 °C".to_string().into()),
            (
                custom_key("main", "custom#mail"),
                "3 new".to_string().into(),
            ),
            (
                custom_key("side", "custom"),
                "other panel".to_string().into(),
            ),
        ]
        .into();
        let extras = extras_of(None, None, None, &written, "main");
        assert_eq!(
            extras.custom,
            [
                ("custom".to_string(), "21 °C".to_string().into()),
                ("custom#mail".to_string(), "3 new".to_string().into()),
            ]
            .into()
        );
        // Each copy with a program of its own is asked by itself.
        let mut panel = PanelProfile {
            right: vec![PanelModule::Custom, PanelModule::Custom.copy_named("mail")],
            ..PanelProfile::default()
        };
        panel.custom.command = vec!["date".to_string()];
        panel.copies.insert(
            "custom#mail".to_string(),
            gevrek_model::settings::ModuleCopy {
                custom: Some(gevrek_model::settings::CustomModule {
                    command: vec!["mail-count".to_string()],
                    ..gevrek_model::settings::CustomModule::default()
                }),
                ..Default::default()
            },
        );
        let wanted = crate::extras::Wanted::of(&[panel]);
        let asked: Vec<(&str, &str)> = wanted
            .custom
            .iter()
            .map(|(key, custom)| (key.as_str(), custom.command[0].as_str()))
            .collect();
        assert_eq!(
            asked,
            [("main/custom", "date"), ("main/custom#mail", "mail-count")]
        );
    }

    #[test]
    fn while_the_modules_are_placed_each_is_a_piece_and_does_nothing_else() {
        let bar = PanelProfile {
            left: vec![PanelModule::Launcher, PanelModule::Workspaces],
            centre: Vec::new(),
            right: vec![PanelModule::Sound, PanelModule::Power],
            ..Default::default()
        };
        let view = view(&windows_state(), "Monitor ACM2702 (1)").expect("the display");
        let system = SystemView {
            volume: Some((40, false)),
            ..SystemView::default()
        };
        let size = egui::vec2(1200.0, 36.0);
        // The frames of a pointer's way: over `from`, down, to `to`, up.
        let drawn = |editing: bool, way: Option<(egui::Pos2, egui::Pos2)>| -> Asked {
            let context = egui::Context::default();
            let mut found = Asked::default();
            let steps: Vec<Vec<egui::Event>> = match way {
                None => vec![Vec::new(), Vec::new()],
                Some((from, to)) => {
                    let button = |pos: egui::Pos2, pressed: bool| egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    };
                    vec![
                        Vec::new(),
                        vec![egui::Event::PointerMoved(from)],
                        vec![button(from, true)],
                        vec![egui::Event::PointerMoved(from + (to - from) * 0.5)],
                        vec![egui::Event::PointerMoved(to)],
                        vec![button(to, false)],
                        Vec::new(),
                    ]
                }
            };
            for events in steps {
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                    events,
                    ..Default::default()
                };
                let mut asked = Asked::default();
                let mut output = context.run_ui(input, |ui| {
                    asked = draw(
                        ui,
                        &Shown {
                            bar: &bar,
                            shadow: None,
                            icon_tint: None,
                            view: &view,
                            accent: egui::Color32::from_rgb(64, 224, 208),
                            quiet: false,
                            notices: 0,
                            mode: "",
                            recording: false,
                            sharing: false,
                            privacy: None,
                            output: "Monitor ACM2702 (1)",
                            tray: &[],
                            system: &system,
                            keyboard: None,
                            extras: &Extras::default(),
                            slide: 0.0,
                            editing,
                            pins: &[],
                            order: &[],
                            pins_locked: false,
                            drop_over: None,
                            numbers: false,
                            keys: false,
                            lively: &Lively::default(),
                        },
                        None,
                    );
                });
                output.textures_delta.clear();
                if asked.module_moved.is_some()
                    || asked.module_grouped.is_some()
                    || asked.pressed.is_some()
                {
                    found.module_moved = asked.module_moved.or(found.module_moved);
                    found.module_grouped = asked.module_grouped.or(found.module_grouped);
                    found.pressed = asked.pressed.or(found.pressed);
                }
                found.pieces = asked.pieces;
            }
            found
        };
        // Not being placed: no pieces are noted.
        assert!(drawn(false, None).pieces.is_empty());
        // Being placed: a piece for each module that stands there.
        let pieces = drawn(true, None).pieces;
        let places: Vec<(usize, usize)> = pieces
            .iter()
            .map(|(side, index, _)| (*side, *index))
            .collect();
        assert_eq!(places.len(), 4, "{places:?}");
        assert!(
            places.contains(&(0, 0)) && places.contains(&(2, 1)),
            "{places:?}"
        );
        let at = |side: usize, index: usize| {
            pieces
                .iter()
                .find(|piece| (piece.0, piece.1) == (side, index))
                .map(|piece| piece.2.center())
                .expect("the piece")
        };
        let near_start = |side: usize, index: usize| {
            pieces
                .iter()
                .find(|piece| (piece.0, piece.1) == (side, index))
                .map(|piece| piece.2.left_center() + egui::vec2(2.0, 0.0))
                .expect("the piece")
        };
        // The power button taken and put down near the start of the
        // workspaces: it is to stand before them, and nothing was pressed.
        let moved = drawn(true, Some((at(2, 1), near_start(0, 1))));
        assert_eq!(moved.module_moved, Some(((2, 1), (0, 1))));
        assert_eq!(moved.module_grouped, None);
        assert_eq!(moved.pressed, None);
        // Put down on their middle: it joins them in a group.
        let grouped = drawn(true, Some((at(2, 1), at(0, 1))));
        assert_eq!(grouped.module_grouped, Some(((2, 1), (0, 1))));
        assert_eq!(grouped.module_moved, None);
        // Put down on the panel beside the pieces, in its middle third:
        // at the end of the middle.
        let beside = drawn(true, Some((at(0, 0), egui::pos2(600.0, 18.0))));
        assert_eq!(beside.module_moved, Some(((0, 0), (1, usize::MAX))));
        // A press on a piece does not do what its module does.
        let pressed = drawn(true, Some((at(0, 0), at(0, 0))));
        assert_eq!(pressed.pressed, None);
        // Not being placed, the same press opens the launcher.
        let pressed = drawn(false, Some((at(0, 0), at(0, 0))));
        assert_eq!(pressed.pressed, Some(PanelModule::Launcher));
    }

    #[test]
    fn a_month_is_laid_out_in_weeks_from_monday_on() {
        // November 2026 begins on a Sunday and has thirty days.
        let november = month_grid(2026, 11);
        assert_eq!(november.len(), 6);
        assert_eq!(november[0], [None, None, None, None, None, None, Some(1)]);
        assert_eq!(november[1][0], Some(2));
        assert_eq!(november[5], [Some(30), None, None, None, None, None, None]);
        // February of a leap year that begins on a Thursday.
        let february = month_grid(2024, 2);
        assert_eq!(
            february[0],
            [None, None, None, Some(1), Some(2), Some(3), Some(4)]
        );
        assert_eq!(february.last().unwrap()[3], Some(29));
        let days: usize = february.iter().flatten().flatten().count();
        assert_eq!(days, 29);
        // A month that fills its weeks exactly: February 2021.
        assert_eq!(month_grid(2021, 2).len(), 4);
        // No such month: nothing.
        assert!(month_grid(2026, 13).is_empty());
        // The month before and after, across a year's end.
        assert_eq!(month_by(2026, 11, 1), (2026, 12));
        assert_eq!(month_by(2026, 12, 1), (2027, 1));
        assert_eq!(month_by(2026, 1, -1), (2025, 12));
    }

    #[test]
    fn a_panels_own_menu_changes_the_configuration_as_it_is_asked() {
        use gevrek_model::settings::{PanelHide, PanelModel};
        let mut config = gevrek_model::config::Config::default();
        // Its settings change nothing: they are opened.
        assert!(!panel_asked(&mut config, "main", PanelAsk::Settings));
        // Another edge; the same edge is no change.
        assert!(panel_asked(
            &mut config,
            "main",
            PanelAsk::Move(PanelEdge::Left)
        ));
        assert!(!panel_asked(
            &mut config,
            "main",
            PanelAsk::Move(PanelEdge::Left)
        ));
        assert_eq!(config.desktop.shell.panels[0].edge, PanelEdge::Left);
        // Out of sight, and back.
        assert!(panel_asked(&mut config, "MAIN", PanelAsk::Hide(true)));
        assert_eq!(config.desktop.shell.panels[0].hide, PanelHide::Always);
        assert_eq!(config.desktop.shell.panels[0].reserved(), 0);
        assert!(!panel_asked(&mut config, "main", PanelAsk::Hide(true)));
        assert!(panel_asked(&mut config, "main", PanelAsk::Hide(false)));
        // A panel more, with an id of its own; and taken away again.
        assert!(panel_asked(
            &mut config,
            "main",
            PanelAsk::Add(PanelModel::Dock)
        ));
        assert!(panel_asked(
            &mut config,
            "main",
            PanelAsk::Add(PanelModel::Dock)
        ));
        let ids: Vec<&str> = config
            .desktop
            .shell
            .panels
            .iter()
            .map(|panel| panel.id.as_str())
            .collect();
        assert_eq!(ids, ["main", "dock", "dock-2"]);
        assert!(config.validate().is_empty(), "{:?}", config.validate());
        assert!(panel_asked(&mut config, "dock", PanelAsk::Remove));
        assert!(!panel_asked(&mut config, "dock", PanelAsk::Remove));
        assert!(!panel_asked(
            &mut config,
            "no such",
            PanelAsk::Move(PanelEdge::Top)
        ));
        assert_eq!(config.desktop.shell.panels.len(), 2);
        // The menu has a line for each, and the edge it is at is marked.
        assert!(!panel_asked(&mut config, "main", PanelAsk::Arrange(true)));
        let bar = &config.desktop.shell.panels[0];
        let lines = panel_lines(bar, 2, false);
        assert_eq!(lines.len(), 11);
        // (Marked while the modules are being placed, and a press ends it.)
        let arranging = panel_lines(bar, 2, true);
        assert_eq!(arranging[1].0, PanelAsk::Arrange(false));
        assert!(arranging[1].3);
        let marked: Vec<PanelAsk> = lines
            .iter()
            .filter(|line| line.3)
            .map(|line| line.0)
            .collect();
        assert_eq!(marked, [PanelAsk::Move(PanelEdge::Left)]);
        assert!(panel_menu_size(bar, 2).y > 200.0);
    }

    #[test]
    fn the_other_button_on_the_panel_itself_asks_for_its_menu() {
        let bar = PanelProfile {
            left: vec![PanelModule::Launcher],
            centre: Vec::new(),
            right: vec![PanelModule::Power],
            ..Default::default()
        };
        let view = view(&windows_state(), "Monitor ACM2702 (1)").expect("the display");
        let context = egui::Context::default();
        let system = SystemView::default();
        let size = egui::vec2(1200.0, 36.0);
        // The other button, pressed and let go at `at`.
        let pressed_at = |at: egui::Pos2| -> Asked {
            let mut asked = Asked::default();
            for step in 0..4 {
                let events = match step {
                    0 => vec![egui::Event::PointerMoved(at)],
                    1 | 2 => vec![egui::Event::PointerButton {
                        pos: at,
                        button: egui::PointerButton::Secondary,
                        pressed: step == 1,
                        modifiers: Default::default(),
                    }],
                    _ => Vec::new(),
                };
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                    events,
                    ..Default::default()
                };
                let mut found = Asked::default();
                let mut output = context.run_ui(input, |ui| {
                    found = draw(
                        ui,
                        &Shown {
                            bar: &bar,
                            shadow: None,
                            icon_tint: None,
                            view: &view,
                            accent: egui::Color32::from_rgb(64, 224, 208),
                            quiet: false,
                            notices: 0,
                            mode: "",
                            recording: false,
                            sharing: false,
                            privacy: None,
                            output: "Monitor ACM2702 (1)",
                            tray: &[],
                            system: &system,
                            keyboard: None,
                            extras: &Extras::default(),
                            slide: 0.0,
                            editing: false,
                            pins: &[],
                            order: &[],
                            pins_locked: false,
                            drop_over: None,
                            numbers: false,
                            keys: false,
                            lively: &Lively::default(),
                        },
                        None,
                    );
                });
                output.textures_delta.clear();
                if found.panel_menu.is_some() || found.pressed.is_some() {
                    asked = found;
                }
            }
            asked
        };
        // In the middle, where nothing stands: the panel's own menu.
        let middle = pressed_at(egui::pos2(600.0, 18.0));
        assert!(middle.panel_menu.is_some());
        // On the launcher's button: not the panel's menu.
        let on_button = pressed_at(egui::pos2(24.0, 18.0));
        assert!(on_button.panel_menu.is_none());
    }

    #[test]
    fn the_launchers_menu_offers_what_windows_start_button_does() {
        use gevrek_system::start_menu::QuickLink;
        let link = |key: &str, name: &str| QuickLink {
            name: name.to_string(),
            file: std::path::PathBuf::from(format!(r"C:\WinX\{key}.lnk")),
            key: key.to_string(),
            elevated: false,
        };
        let lines = quick_link_lines(&[
            vec![link("Device Manager", "Device Manager")],
            vec![
                link("Task Manager", "Task Manager"),
                link("Windows Explorer", "File Explorer"),
            ],
            vec![link("Desktop", "Desktop")],
        ]);
        let words: Vec<&str> = lines.iter().map(|line| line.words.as_str()).collect();
        // gevrek's power menu where Windows has its own: before the last.
        assert_eq!(
            words,
            [
                "Device Manager",
                "Task Manager",
                "File Explorer",
                "Shut down or sign out",
                "Desktop"
            ]
        );
        assert!(lines.iter().all(|line| line.live));
        // Each is opened as the shell opens its shortcut.
        assert_eq!(
            lines[1].doing,
            Some(Doing::Start(crate::pins::Start::Open(
                r"C:\WinX\Task Manager.lnk".to_string()
            )))
        );
        assert_eq!(lines[1].sign, icons::CPU);
        assert_eq!(lines[2].sign, icons::FOLDER);
        // The power menu is the shell's own, asked for as a binding does.
        assert_eq!(lines[3].doing, None);
        assert!(lines[3]
            .command
            .as_deref()
            .is_some_and(|command| command.contains("power_menu")));
        // What Windows does in its taskbar gevrek does itself: the desktop
        // shown, the launcher for the search, the Run dialog asked for.
        assert_eq!(lines[4].doing, None);
        assert_eq!(
            lines[4].command.as_deref(),
            Some(r#"{"command":"show_desktop"}"#)
        );
        let search = quick_link_lines(&[vec![link("Search", "Search")]]);
        assert!(search[0]
            .command
            .as_deref()
            .is_some_and(|command| command.contains("launcher")));
        // One group: the power menu last. None: the few everyone looks for.
        let one = quick_link_lines(&[vec![link("Run", "Run")]]);
        assert_eq!(one.len(), 2);
        assert_eq!(
            one[0].doing,
            Some(Doing::Start(crate::pins::Start::Command {
                exec: vec!["rundll32.exe".to_string(), "shell32.dll,#61".to_string()],
                cwd: None,
            }))
        );
        assert_eq!(one[1].words, "Shut down or sign out");
        let none: Vec<String> = quick_link_lines(&[])
            .into_iter()
            .map(|line| line.words)
            .collect();
        assert_eq!(
            none,
            [
                "Task Manager",
                "Settings",
                "File Explorer",
                "Shut down or sign out"
            ]
        );
    }

    #[test]
    fn down_a_side_words_are_turned_kept_short_or_left_out() {
        use gevrek_model::settings::{PanelEdge, PanelStyle, SideText};
        let mut view = view(&windows_state(), "Monitor ACM2702 (1)").expect("the display");
        view.title = "a window with a title of some length".to_string();
        view.tabs = ["Web", "Mail", "Terminal"]
            .iter()
            .enumerate()
            .map(|(index, name)| Tab {
                name: name.to_string(),
                label: name.to_string(),
                configured: true,
                shown: index == 0,
                windows: 1,
                urgent: false,
            })
            .collect();
        // (Each group on a piece of its own: how long each came to be.)
        let drawn = |side_text: SideText| -> Vec<f32> {
            let bar = PanelProfile {
                edge: PanelEdge::Left,
                style: PanelStyle::Islands,
                height: 40,
                padding: 0,
                side_text,
                left: vec![PanelModule::Workspaces],
                centre: vec![PanelModule::Title],
                right: vec![PanelModule::Sound],
                ..Default::default()
            };
            panel_drawn(&bar, &view, egui::vec2(40.0, 1000.0), 6, None)
                .reach
                .iter()
                .map(|piece| piece.height())
                .collect()
        };
        let (turned, stacked, signs) = (
            drawn(SideText::Rotated),
            drawn(SideText::Stacked),
            drawn(SideText::Signs),
        );
        // Turned: the workspaces by their whole names, which makes them
        // longer than their first letters; the title in the middle, as
        // long as it is told to be; the sound with its number beside its
        // sign's place.
        assert_eq!(turned.len(), 3, "{turned:?}");
        assert!(turned[0] > stacked[0] + 20.0, "{turned:?} {stacked:?}");
        assert!((turned[1] - 260.0).abs() < 1.0, "{turned:?}");
        // Upright and short: no title (it is as long as it is), and the
        // sound's number under its sign.
        assert_eq!(stacked.len(), 2, "{stacked:?}");
        assert!(turned[2] > stacked[1], "{turned:?} {stacked:?}");
        // The signs alone: the sound without its number; the workspaces
        // still by their letters, which is all they have.
        assert_eq!(signs.len(), 2, "{signs:?}");
        assert!(signs[1] < stacked[1], "{signs:?} {stacked:?}");
        assert_eq!(signs[0], stacked[0]);
        // Along the top nothing of this counts.
        let lying = |side_text: SideText| {
            let bar = PanelProfile {
                side_text,
                style: PanelStyle::Islands,
                left: vec![PanelModule::Workspaces],
                centre: vec![PanelModule::Title],
                right: vec![PanelModule::Sound],
                ..Default::default()
            };
            panel_drawn(&bar, &view, egui::vec2(1600.0, 36.0), 6, None).reach
        };
        assert_eq!(lying(SideText::Rotated), lying(SideText::Signs));
    }

    #[test]
    fn centre_title_yields_to_the_controls_on_a_narrow_display() {
        let mut view = view(&windows_state(), "Monitor ACM2702 (1)").unwrap();
        view.title = "Long project name ".repeat(25);
        for title_width in [0, 360] {
            let bar = PanelProfile {
                style: PanelStyle::Islands,
                title_width,
                left: vec![PanelModule::Launcher],
                centre: vec![PanelModule::Title],
                right: vec![
                    PanelModule::Sound,
                    PanelModule::Clock,
                    PanelModule::ControlCentre,
                    PanelModule::Power,
                ],
                ..Default::default()
            };
            for width in [600., 760., 1024.] {
                let mut pieces = panel_drawn(&bar, &view, egui::vec2(width, 36.), 3, None).reach;
                pieces.sort_by(|a, b| a.left().total_cmp(&b.left()));
                assert!(pieces.len() >= 2);
                assert!(
                    pieces
                        .windows(2)
                        .all(|pair| pair[0].right() <= pair[1].left()),
                    "{width} {pieces:?}"
                );
            }
        }
    }

    #[test]
    fn down_a_side_the_ends_of_the_panel_keep_apart() {
        use gevrek_model::settings::{PanelEdge, PanelStyle};
        let bar = PanelProfile {
            edge: PanelEdge::Left,
            style: PanelStyle::Islands,
            height: 40,
            left: vec![
                PanelModule::Launcher,
                PanelModule::Workspaces,
                PanelModule::Layout,
                PanelModule::Taskbar,
            ],
            centre: Vec::new(),
            right: vec![
                PanelModule::Sound,
                PanelModule::Battery,
                PanelModule::Clock,
                PanelModule::Power,
            ],
            ..Default::default()
        };
        let mut view = view(&windows_state(), "Monitor ACM2702 (1)").expect("the display");
        view.tasks = (0..40)
            .map(|id| Task {
                id,
                title: format!("window {id}"),
                class: String::new(),
                icon: String::new(),
                focused: id == 3,
                shown: true,
                minimized: false,
                floating: false,
                on_top: false,
                urgent: false,
                facts: Default::default(),
                app: String::new(),
            })
            .collect();
        let system = SystemView {
            volume: Some((40, false)),
            battery: Some(gevrek_system::status::Battery {
                percent: 60,
                charging: false,
            }),
            network: None,
            brightness: None,
            privacy: Default::default(),
        };
        let context = egui::Context::default();
        let mut reach = Vec::new();
        // (Thrice: what is at the end is placed by how long it was.)
        for _ in 0..3 {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(40.0, 700.0),
                )),
                ..Default::default()
            };
            let mut output = context.run_ui(input, |ui| {
                reach = draw(
                    ui,
                    &Shown {
                        bar: &bar,
                        shadow: None,
                        icon_tint: None,
                        view: &view,
                        accent: egui::Color32::from_rgb(64, 224, 208),
                        quiet: false,
                        notices: 0,
                        mode: "",
                        recording: false,
                        sharing: false,
                        privacy: None,
                        output: "Monitor ACM2702 (1)",
                        tray: &[],
                        system: &system,
                        keyboard: None,
                        extras: &Extras::default(),
                        slide: 0.0,
                        editing: false,
                        pins: &[],
                        order: &[],
                        pins_locked: false,
                        drop_over: None,
                        numbers: false,
                        keys: false,
                        lively: &Lively::default(),
                    },
                    None,
                )
                .reach;
            });
            output.textures_delta.clear();
        }
        assert_eq!(reach.len(), 2, "{reach:?}");
        let (start, end) = (reach[0], reach[1]);
        assert!(start.top() < end.top());
        // (Each piece reaches as far beyond what stands on it as the
        // panel's own edge is from its first module.)
        let beyond = bar.padding as f32;
        assert!(
            start.bottom() - beyond <= end.top() + beyond + 0.5,
            "{start:?} and {end:?}"
        );
        assert!(end.bottom() <= 700.5, "{end:?}");
        assert!(start.height() > 200.0 && end.height() > 80.0);
    }

    /// All the buttons stand while each has the least a button is long;
    /// then as many of the shortest as fit beside the one for the rest.
    #[test]
    fn the_buttons_of_the_taskbar_share_the_room_they_have() {
        // Room for all at the width that is wanted.
        assert_eq!(task_fit(1000.0, 8.0, 3, 150.0), (150.0, 3));
        // Narrower, each its share.
        let (each, fits) = task_fit(400.0, 8.0, 5, 150.0);
        assert_eq!(fits, 5);
        assert!((each - (400.0 - 32.0) / 5.0).abs() < 0.01, "{each}");
        // Down to the least, and not below it.
        assert_eq!(
            task_fit(5.0 * 28.0 + 4.0 * 8.0, 8.0, 5, 150.0),
            (TASK_LEAST, 5)
        );
        let (each, fits) = task_fit(5.0 * 28.0 + 4.0 * 8.0 - 1.0, 8.0, 5, 150.0);
        assert_eq!(each, TASK_LEAST);
        assert!(fits < 5);
        // What stands is never longer than the room.
        for room in [0.0_f32, 10.0, 29.0, 31.0, 66.0, 100.0, 333.0, 2000.0] {
            for count in [0_usize, 1, 2, 7, 40, 300] {
                for wanted in [0.0, 28.0, 150.0, f32::INFINITY] {
                    let (each, fits) = task_fit(room, 8.0, count, wanted);
                    assert!(each >= TASK_LEAST && fits <= count);
                    let more = if fits < count { TASK_MORE } else { 0.0 };
                    let pieces = fits + usize::from(fits < count);
                    let long = each * fits as f32 + more + 8.0 * pieces.saturating_sub(1) as f32;
                    // (But the button for the rest alone, which is there
                    // whatever the room.)
                    assert!(
                        long <= room.max(TASK_MORE) + 0.01,
                        "{long} in {room}: {count} at {wanted}"
                    );
                }
            }
        }
    }

    /// The windows of one program under one button: always, never, or
    /// when there is no room for a button each.
    #[test]
    fn the_windows_of_a_program_stand_under_one_button() {
        let task = |id: u64, icon: &str, class: &str| Task {
            id,
            title: format!("window {id}"),
            class: class.to_string(),
            icon: icon.to_string(),
            focused: false,
            shown: true,
            minimized: false,
            floating: false,
            on_top: false,
            urgent: false,
            facts: Default::default(),
            app: String::new(),
        };
        let tasks = [
            task(1, "firefox", "Navigator"),
            task(2, "", "term"),
            task(3, "firefox", "Navigator"),
            task(4, "", ""),
            task(5, "", "term"),
            task(6, "", ""),
        ];
        let ids = |buttons: Vec<Vec<&Task>>| -> Vec<Vec<u64>> {
            buttons
                .iter()
                .map(|button| button.iter().map(|task| task.id).collect())
                .collect()
        };
        let apart: Vec<Vec<u64>> = (1..=6).map(|id| vec![id]).collect();
        // (A window that says nothing of its program stands alone.)
        let together = vec![vec![1, 3], vec![2, 5], vec![4], vec![6]];
        use TaskGrouping::{Always, Never, WhenFull};
        assert_eq!(ids(task_buttons(&tasks, Never, false)), apart);
        assert_eq!(ids(task_buttons(&tasks, WhenFull, true)), apart);
        assert_eq!(ids(task_buttons(&tasks, WhenFull, false)), together);
        assert_eq!(ids(task_buttons(&tasks, Always, true)), together);
    }

    /// Where the groups of a panel came to stand (islands: each piece
    /// reaches as far beyond its group as the panel's padding), and what
    /// the last frame asked, after `frames` frames; a press at `press`
    /// in the last one.
    fn panel_drawn(
        bar: &PanelProfile,
        view: &View,
        size: egui::Vec2,
        frames: usize,
        press: Option<egui::Pos2>,
    ) -> Asked {
        panel_drawn_pinned(bar, view, &[], size, frames, press)
    }

    /// The same, with programs pinned to the taskbar.
    fn panel_drawn_pinned(
        bar: &PanelProfile,
        view: &View,
        pins: &[Pinned],
        size: egui::Vec2,
        frames: usize,
        press: Option<egui::Pos2>,
    ) -> Asked {
        let system = SystemView {
            volume: Some((40, false)),
            battery: None,
            network: None,
            brightness: None,
            privacy: Default::default(),
        };
        let context = egui::Context::default();
        let mut asked = Asked::default();
        for frame in 0..frames {
            let mut events = Vec::new();
            if let Some(at) = press {
                // (Over it, down on it, and up again: three frames.)
                let step = frame + 3;
                if step == frames {
                    events.push(egui::Event::PointerMoved(at));
                } else if step == frames + 1 {
                    events.push(egui::Event::PointerButton {
                        pos: at,
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: Default::default(),
                    });
                } else if step == frames + 2 {
                    events.push(egui::Event::PointerButton {
                        pos: at,
                        button: egui::PointerButton::Primary,
                        pressed: false,
                        modifiers: Default::default(),
                    });
                }
            }
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                events,
                ..Default::default()
            };
            let mut output = context.run_ui(input, |ui| {
                asked = draw(
                    ui,
                    &Shown {
                        bar,
                        shadow: None,
                        icon_tint: None,
                        view,
                        accent: egui::Color32::from_rgb(64, 224, 208),
                        quiet: false,
                        notices: 0,
                        mode: "",
                        recording: false,
                        sharing: false,
                        privacy: None,
                        output: "Monitor ACM2702 (1)",
                        tray: &[],
                        system: &system,
                        keyboard: None,
                        extras: &Extras::default(),
                        slide: 0.0,
                        editing: false,
                        pins,
                        order: &[],
                        pins_locked: false,
                        drop_over: None,
                        numbers: false,
                        keys: false,
                        lively: &Lively::default(),
                    },
                    None,
                );
            });
            output.textures_delta.clear();
        }
        asked
    }

    fn pinned(key: &str, name: &str) -> Pinned {
        Pinned {
            key: key.to_string(),
            name: name.to_string(),
            icon: String::new(),
            pin: gevrek_system::pins::Pin::app(key),
            missing: false,
            starting: false,
        }
    }

    fn pinned_line() -> Pinned {
        Pinned {
            key: String::new(),
            name: String::new(),
            icon: String::new(),
            pin: gevrek_system::pins::Pin::of(gevrek_system::pins::What::Separator),
            missing: false,
            starting: false,
        }
    }

    #[test]
    #[ignore = "local measurement of taskbar grouping"]
    fn measure_taskbar_grouping() {
        for count in [12, 120, 600] {
            let tasks: Vec<_> = (0..count)
                .map(|id| task_of(id, "", &format!("app-{}", id % (count / 2))))
                .collect();
            let start = std::time::Instant::now();
            for _ in 0..100 {
                std::hint::black_box(task_buttons(&tasks, TaskGrouping::Always, false));
            }
            println!("{count} tasks, 100 groups: {:?}", start.elapsed());
        }
    }

    fn task_of(id: u64, app: &str, class: &str) -> Task {
        Task {
            id,
            title: format!("window {id}"),
            class: class.to_string(),
            icon: class.to_string(),
            focused: false,
            shown: true,
            minimized: false,
            floating: false,
            on_top: false,
            urgent: false,
            facts: gevrek_system::pins::Facts {
                class: class.to_string(),
                ..Default::default()
            },
            app: app.to_string(),
        }
    }

    /// What the places of a taskbar are, in words: a pinned program by
    /// its key and its windows, a line, the windows of the others.
    fn said(slots: &[Slot]) -> Vec<String> {
        slots
            .iter()
            .map(|slot| {
                let windows: Vec<String> = slot
                    .windows
                    .iter()
                    .map(|task| task.id.to_string())
                    .collect();
                if slot.is_line() {
                    "|".to_string()
                } else if let Some(pin) = slot.pin {
                    format!("{}[{}]", pin.key, windows.join(","))
                } else {
                    format!("({})", windows.join(","))
                }
            })
            .collect()
    }

    /// Pinned programs stand in their order, lit with their windows where
    /// they run; the others after them (a line between), among them, or
    /// not at all.
    #[test]
    fn pinned_programs_have_their_places_and_the_others_stand_by_the_setting() {
        use RunningPlace::*;
        use TaskGrouping::*;
        let mut htop = pinned("/usr/bin/htop", "htop");
        htop.pin = gevrek_system::pins::Pin::of(gevrek_system::pins::What::Command {
            exec: vec!["/usr/bin/htop".to_string()],
            cwd: None,
        });
        htop.pin.windows.class = "htop".to_string();
        let pins = vec![
            pinned_line(),
            pinned("org.web", "Web"),
            pinned_line(),
            pinned_line(),
            htop,
            pinned("org.mail", "Mail"),
        ];
        let tasks = vec![
            task_of(1, "org.web", "web"),
            task_of(2, "", "editor"),
            task_of(3, "org.web", "web"),
            task_of(4, "", "htop"),
            task_of(5, "", "editor"),
        ];
        let slots = |grouping, running, order: &[String]| {
            said(&task_slots(&pins, &tasks, grouping, false, running, order))
        };
        // (No line at the start; one where two were.)
        assert_eq!(
            slots(Always, AfterSeparator, &[]),
            [
                "org.web[1,3]",
                "|",
                "/usr/bin/htop[4]",
                "org.mail[]",
                "|",
                "(2,5)"
            ]
        );
        assert_eq!(
            slots(Always, After, &[]),
            [
                "org.web[1,3]",
                "|",
                "/usr/bin/htop[4]",
                "org.mail[]",
                "(2,5)"
            ]
        );
        // A button for each window, in its pin's place.
        assert_eq!(
            slots(Never, Hidden, &[]),
            [
                "org.web[1]",
                "org.web[3]",
                "|",
                "/usr/bin/htop[4]",
                "org.mail[]"
            ]
        );
        // Among them: where the order put them; a pin the order does not
        // name after the one before it; the rest at the end.
        let order = [
            "exe:/x".to_string(),
            "class:editor".to_string(),
            "pin:org.web".to_string(),
        ];
        assert_eq!(
            said(&task_slots(&pins, &tasks, Always, false, Mixed, &order)),
            [
                "(2,5)",
                "org.web[1,3]",
                "|",
                "/usr/bin/htop[4]",
                "org.mail[]"
            ]
        );
        // Nothing pinned: as the taskbar was, and no line.
        assert_eq!(
            said(&task_slots(&[], &tasks, Always, false, AfterSeparator, &[])),
            ["(1,3)", "(2,5)", "(4)"]
        );
        let none: [Task; 0] = [];
        assert_eq!(
            said(&task_slots(
                &pins,
                &none,
                Always,
                false,
                AfterSeparator,
                &[]
            )),
            ["org.web[]", "|", "/usr/bin/htop[]", "org.mail[]"]
        );
        // What a place is known by when it is taken and put down.
        let all = task_slots(&pins, &tasks, Never, true, AfterSeparator, &[]);
        let keys: Vec<(String, String)> = all
            .iter()
            .map(|slot| (slot.key(), slot.program()))
            .collect();
        assert_eq!(
            keys[0],
            ("pin:org.web".to_string(), "pin:org.web".to_string())
        );
        assert_eq!(
            keys.last().unwrap(),
            &("window:5".to_string(), "class:editor".to_string())
        );
    }

    #[test]
    fn a_windows_program_is_known_by_the_strongest_it_says() {
        let mut task = task_of(9, "", "");
        assert_eq!(task_key(&task), "lone:9");
        task.facts.class = "Editor".to_string();
        assert_eq!(task_key(&task), "class:editor");
        task.facts.exe = "C:\\Tools\\Edit.exe".to_string();
        assert_eq!(task_key(&task), "exe:c:/tools/edit.exe");
        task.app = "Org.Edit".to_string();
        assert_eq!(task_key(&task), "app:org.edit");
    }

    /// The menu of a button of the taskbar: a pinned program is opened
    /// or taken off; a window's program is pinned (or taken off where it
    /// is pinned), another window of it opened where it is installed; and
    /// what can be done with the window.
    #[test]
    fn the_menu_of_a_button_pins_and_opens_its_program() {
        use gevrek_model::command::{DispatchCommand, PinsAction};
        let monitor = serde_json::json!({
            "is_focused": true, "workspace": {"id": 1}, "workspaces": [
                {"id": 1, "name": "1", "detailed_windows": [
                    {"window_id": 1, "title": "web", "class": "web", "is_floating": true},
                    {"window_id": 2, "title": "tool", "class": "tool"},
                ]},
            ]
        });
        let mut view = view_of(&monitor);
        view.tasks[0].app = "org.web".to_string();
        let pins = vec![pinned("org.web", "Web"), pinned("org.mail", "Mail")];
        let words = |lines: &[TaskLine]| -> Vec<String> {
            lines.iter().map(|line| line.words.clone()).collect()
        };
        let asks = |line: &TaskLine| -> PinsAction {
            match serde_json::from_str(line.command.as_deref().unwrap()).unwrap() {
                DispatchCommand::Pins { action } => action,
                other => panic!("{other:?}"),
            }
        };
        // A pinned program that does not run.
        let mail = TaskTarget {
            window: None,
            pin: Some("org.mail".to_string()),
        };
        let lines = task_lines(&view, &mail, &pins, "main", false, &Jump::default()).unwrap();
        assert_eq!(
            words(&lines),
            ["Open", "Unpin from panel", "Lock pinned programs"]
        );
        assert!(!lines[2].marked);
        assert_eq!(
            asks(&lines[2]),
            PinsAction::Lock {
                locked: Some(true),
                list: Some("main".to_string())
            }
        );
        let locked = task_lines(&view, &mail, &pins, "main", true, &Jump::default()).unwrap();
        assert!(locked[2].marked);
        assert_eq!(
            asks(&lines[1]),
            PinsAction::Unpin {
                pin: "org.mail".to_string(),
                list: Some("main".to_string())
            }
        );
        // A window of a pinned program.
        let web = TaskTarget {
            window: Some(1),
            pin: Some("org.web".to_string()),
        };
        let lines = task_lines(&view, &web, &pins, "main", false, &Jump::default()).unwrap();
        assert_eq!(
            words(&lines),
            [
                "Open another window",
                "Unpin from panel",
                "Lock pinned programs",
                "Centre on this display, or put back",
                "Keep on top",
                "Close window"
            ]
        );
        assert!(lines[4].live && !lines[4].marked);
        assert_eq!(lines[5].doing, Some(Doing::Close(vec![1])));
        // A window of a program that is not pinned or installed.
        let tool = TaskTarget {
            window: Some(2),
            pin: None,
        };
        let lines = task_lines(&view, &tool, &pins, "main", false, &Jump::default()).unwrap();
        assert_eq!(
            words(&lines),
            [
                "Pin to panel",
                "Centre on this display, or put back",
                "Keep on top (floating windows only)",
                "Close window"
            ]
        );
        assert_eq!(
            asks(&lines[0]),
            PinsAction::PinWindow {
                window: 2,
                list: Some("main".to_string()),
                at: None
            }
        );
        assert!(!lines[2].live);
        // A panel that shows no pinned programs pins none.
        let lines = task_lines(&view, &tool, &[], "", false, &Jump::default()).unwrap();
        assert_eq!(lines.len(), 3);
        // A window that is gone: no menu.
        let gone = TaskTarget {
            window: Some(77),
            pin: None,
        };
        assert_eq!(
            task_lines(&view, &gone, &pins, "main", false, &Jump::default()),
            None
        );
        assert_ne!(mail.menu_key(), web.menu_key());
    }

    /// A frame of a panel drawn again and again in one context: what
    /// happens in it, and where something is dragged over it.
    struct Frame {
        events: Vec<egui::Event>,
        drop_over: Option<egui::Pos2>,
    }

    fn at_rest() -> Frame {
        Frame {
            events: Vec::new(),
            drop_over: None,
        }
    }

    fn moved_to(at: egui::Pos2) -> Frame {
        Frame {
            events: vec![egui::Event::PointerMoved(at)],
            drop_over: None,
        }
    }

    fn button(at: egui::Pos2, pressed: bool) -> Frame {
        Frame {
            events: vec![egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            }],
            drop_over: None,
        }
    }

    /// A taskbar and its pins, drawn a frame after another.
    struct Bench {
        bar: PanelProfile,
        view: View,
        pins: Vec<Pinned>,
        locked: bool,
        numbers: bool,
        keys: bool,
        lively: Lively,
        wheel: Wheel,
        size: egui::Vec2,
        context: egui::Context,
        time: f64,
        /// What a screen reader was told in the last frame (where one
        /// asked).
        told: Option<egui::accesskit::TreeUpdate>,
    }

    impl Bench {
        fn new(view: View, pins: Vec<Pinned>) -> Bench {
            Bench {
                bar: PanelProfile {
                    left: vec![PanelModule::Taskbar],
                    right: Vec::new(),
                    centre: Vec::new(),
                    ..PanelProfile::default()
                },
                view,
                pins,
                locked: false,
                numbers: false,
                keys: false,
                lively: Lively::default(),
                wheel: Wheel::default(),
                size: egui::vec2(800.0, 36.0),
                context: egui::Context::default(),
                time: 0.0,
                told: None,
            }
        }

        fn frame(&mut self, frame: Frame) -> Asked {
            let system = SystemView {
                volume: None,
                battery: None,
                network: None,
                brightness: None,
                privacy: Default::default(),
            };
            self.time += 1.0 / 60.0;
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, self.size)),
                events: frame.events,
                time: Some(self.time),
                focused: true,
                ..Default::default()
            };
            let mut asked = Asked::default();
            let mut output = self.context.run_ui(input, |ui| {
                asked = draw(
                    ui,
                    &Shown {
                        bar: &self.bar,
                        shadow: None,
                        icon_tint: None,
                        view: &self.view,
                        accent: egui::Color32::from_rgb(64, 224, 208),
                        quiet: false,
                        notices: 0,
                        mode: "",
                        recording: false,
                        sharing: false,
                        privacy: None,
                        output: "Monitor ACM2702 (1)",
                        tray: &[],
                        system: &system,
                        keyboard: None,
                        extras: &Extras::default(),
                        slide: 0.0,
                        editing: false,
                        pins: &self.pins,
                        order: &[],
                        pins_locked: self.locked,
                        drop_over: frame.drop_over,
                        numbers: self.numbers,
                        keys: self.keys,
                        lively: &self.lively,
                    },
                    Some(&mut self.wheel),
                );
            });
            output.textures_delta.clear();
            self.told = output.platform_output.accesskit_update.take();
            asked
        }

        /// Where the button that says these words stands (found by its
        /// hint, the pointer passed along the panel).
        fn find(&mut self, words: &str) -> egui::Rect {
            for _ in 0..3 {
                self.frame(at_rest());
            }
            let mut x = 0.0;
            while x < self.size.x {
                let asked = self.frame(moved_to(egui::pos2(x, self.size.y / 2.0)));
                if let Some((place, said)) = asked.hint {
                    if said.starts_with(words) {
                        self.frame(moved_to(egui::pos2(-50.0, -50.0)));
                        return place;
                    }
                }
                x += 4.0;
            }
            panic!("no button says {words:?}");
        }

        /// Take what stands at `from` and carry it to `to` in steps, let
        /// it go there, and let it settle: all that was asked meanwhile.
        fn drag(&mut self, from: egui::Pos2, to: egui::Pos2) -> Vec<Asked> {
            let mut all = vec![self.frame(moved_to(from)), self.frame(button(from, true))];
            for step in 1..=12 {
                let part = step as f32 / 12.0;
                all.push(self.frame(moved_to(from + (to - from) * part)));
            }
            all.push(self.frame(button(to, false)));
            for _ in 0..3 {
                all.push(self.frame(at_rest()));
            }
            all
        }
    }

    fn key(key: egui::Key, shift: bool) -> Frame {
        Frame {
            events: vec![egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers {
                    shift,
                    ..Default::default()
                },
            }],
            drop_over: None,
        }
    }

    /// A program's two windows, the second with the keyboard, and a
    /// window of another program; their buttons by program.
    fn two_of_a_program() -> View {
        view_of(&serde_json::json!({
            "is_focused": true, "workspace": {"id": 1}, "workspaces": [
                {"id": 1, "name": "1", "detailed_windows": [
                    {"window_id": 1, "title": "Draft", "class": "editor"},
                    {"window_id": 2, "title": "Notes", "class": "editor", "is_focused": true},
                    {"window_id": 3, "title": "Terminal", "class": "term"},
                ]},
            ]
        }))
    }

    /// The command that goes to a button by its number: a program that
    /// does not run starts; one that runs is shown, or its next window
    /// where it has the keyboard; another window where asked.
    #[test]
    fn a_button_is_gone_to_by_its_number() {
        let numbered = [
            Numbered {
                program: Some("org.web".into()),
                pinned: true,
                ..Default::default()
            },
            Numbered {
                program: Some("org.mail".into()),
                pinned: true,
                windows: vec![7, 8, 9],
                chosen: Some(8),
                has_keys: None,
            },
            Numbered {
                program: Some("org.files".into()),
                pinned: false,
                windows: vec![4, 5],
                chosen: Some(4),
                has_keys: Some(5),
            },
            Numbered {
                program: None,
                pinned: false,
                windows: vec![6],
                chosen: Some(6),
                has_keys: Some(6),
            },
        ];
        assert_eq!(
            activated(&numbered, 1, false),
            Some(Activation::Start("org.web".into()))
        );
        assert_eq!(activated(&numbered, 2, false), Some(Activation::Go(8)));
        assert_eq!(
            activated(&numbered, 2, true),
            Some(Activation::Start("org.mail".into()))
        );
        // (In use: the next of its windows, round to the first.)
        assert_eq!(activated(&numbered, 3, false), Some(Activation::Go(4)));
        // In use, and alone: nothing; nor where nothing is known to start.
        assert_eq!(activated(&numbered, 4, false), None);
        assert_eq!(activated(&numbered, 4, true), None);
        assert_eq!(activated(&numbered, 0, false), None);
        assert_eq!(activated(&numbered, 5, false), None);
    }

    /// The taskbar says its buttons in the order of their numbers; with
    /// the keyboard, the arrows go along them and Enter presses one (with
    /// Shift: another window), and Escape gives the keyboard back.
    #[test]
    fn the_taskbar_numbers_its_buttons_and_goes_along_them_by_the_keys() {
        let pins = vec![pinned("org.web", "Web"), pinned("org.mail", "Mail")];
        let mut bench = Bench::new(two_of_a_program(), pins);
        bench.bar.task_grouping = TaskGrouping::Always;
        let asked = bench.frame(at_rest());
        let said: Vec<_> = asked
            .numbered
            .iter()
            .map(|button| (button.pinned, button.windows.clone(), button.has_keys))
            .collect();
        assert_eq!(
            said,
            [
                (true, vec![], None),
                (true, vec![], None),
                (false, vec![1, 2], Some(2)),
                (false, vec![3], None),
            ]
        );
        // (The numbers drawn change nothing that is asked.)
        bench.numbers = true;
        assert_eq!(bench.frame(at_rest()).numbered, asked.numbered);
        bench.numbers = false;

        // The keyboard starts on the button in use; back twice, Enter.
        bench.keys = true;
        bench.frame(at_rest());
        bench.frame(key(egui::Key::ArrowLeft, false));
        bench.frame(key(egui::Key::ArrowLeft, false));
        let asked = bench.frame(key(egui::Key::Enter, false));
        assert_eq!(asked.open_pin.as_deref(), Some("org.web"));
        assert!(asked.leave_keys);
        // End, then Enter: the last button's window.
        bench.frame(key(egui::Key::End, false));
        let asked = bench.frame(key(egui::Key::Enter, false));
        assert_eq!(asked.go, Some(3));
        // Escape.
        let asked = bench.frame(key(egui::Key::Escape, false));
        assert!(asked.leave_keys);
        assert!(asked.open_pin.is_none() && asked.go.is_none());
        // Without the keyboard, the keys do nothing.
        bench.keys = false;
        let asked = bench.frame(key(egui::Key::Enter, false));
        assert!(asked.open_pin.is_none() && asked.go.is_none() && !asked.leave_keys);
    }

    /// A press on a program's several windows lists them, or (as the
    /// panel has it) goes to the next; the wheel over them goes through
    /// them; a press on the window in use minimizes it where the panel
    /// has it so, and does nothing otherwise.
    #[test]
    fn a_press_and_the_wheel_go_through_a_programs_windows() {
        let mut bench = Bench::new(two_of_a_program(), Vec::new());
        bench.bar.task_grouping = TaskGrouping::Always;
        let editor = bench.find("2 windows");
        let press = |bench: &mut Bench, at: egui::Pos2| {
            bench.frame(moved_to(at));
            bench.frame(button(at, true));
            let asked = bench.frame(button(at, false));
            bench.frame(moved_to(egui::pos2(-50.0, -50.0)));
            asked
        };
        let asked = press(&mut bench, editor.center());
        assert_eq!(asked.task_menu.map(|(_, ids)| ids), Some(vec![1, 2]));
        assert_eq!(asked.go, None);
        bench.bar.task_press = TaskPress::Cycle;
        let asked = press(&mut bench, editor.center());
        assert_eq!(asked.go, Some(1));
        assert!(asked.task_menu.is_none());
        // The wheel: a notch towards the user, the next; away, the one
        // before (round to the last).
        bench.frame(moved_to(editor.center()));
        let notch = |towards: bool| Frame {
            events: vec![egui::Event::MouseWheel {
                source: egui::MouseWheelSource::Wheel,
                unit: egui::MouseWheelUnit::Line,
                delta: egui::vec2(0.0, if towards { -1.0 } else { 1.0 }),
                phase: egui::TouchPhase::Move,
                modifiers: egui::Modifiers::NONE,
            }],
            drop_over: None,
        };
        let turned: Vec<_> = [true, false]
            .into_iter()
            .map(|towards| {
                let asked = bench.frame(notch(towards));
                (asked.go, asked.show)
            })
            .collect();
        assert_eq!(turned, [(Some(1), None), (Some(1), None)]);
        bench.frame(moved_to(egui::pos2(-50.0, -50.0)));
        // The window in use, alone on its button: nothing, or minimized.
        bench.bar.task_grouping = TaskGrouping::Never;
        let notes = bench.find("Notes");
        let asked = press(&mut bench, notes.center());
        assert!(!asked.minimize && asked.go.is_none());
        bench.bar.task_press = TaskPress::Minimize;
        let asked = press(&mut bench, notes.center());
        assert!(asked.minimize);
        let terminal = bench.find("Terminal");
        let asked = press(&mut bench, terminal.center());
        assert!(!asked.minimize);
        assert_eq!(asked.go, Some(3));
    }

    /// A screen reader is told each button of the taskbar as a button,
    /// with what its hint says, and which window is in use.
    #[test]
    fn a_screen_reader_is_told_the_taskbars_buttons() {
        use egui::accesskit::Role;
        let monitor = serde_json::json!({
            "is_focused": true, "workspace": {"id": 1}, "workspaces": [
                {"id": 1, "name": "1", "detailed_windows": [
                    {"window_id": 1, "title": "Song", "class": "player", "is_focused": true},
                    {"window_id": 2, "title": "Chat", "class": "chat", "is_urgent": true},
                ]},
            ]
        });
        let mut bench = Bench::new(view_of(&monitor), Vec::new());
        bench.bar.task_grouping = TaskGrouping::Never;
        bench.frame(at_rest());
        assert!(bench.told.is_none(), "nothing is made for nobody");
        bench.context.enable_accesskit();
        bench.frame(at_rest());
        bench.frame(at_rest());
        let told = bench.told.clone().expect("a tree for the screen reader");
        let button = |name: &str| {
            told.nodes
                .iter()
                .map(|(_, node)| node)
                .find(|node| node.label().is_some_and(|label| label.starts_with(name)))
                .unwrap_or_else(|| panic!("no node is called {name}"))
                .clone()
        };
        // (egui tells which is in use as a button that is pressed in.)
        let song = button("Song");
        assert_eq!(song.role(), Role::Button);
        assert_eq!(song.toggled(), Some(egui::accesskit::Toggled::True));
        let chat = button("Chat");
        assert_eq!(chat.label(), Some("Chat (asks for attention)"));
        assert_eq!(chat.toggled(), Some(egui::accesskit::Toggled::False));
    }

    /// Under the pointer a button grows the most and those beside it less,
    /// moved aside so that they still lie side by side; a reach away
    /// nothing grows.
    #[test]
    fn magnified_buttons_lie_side_by_side() {
        let (long, much) = (30.0, 0.6);
        let reach = MAGNIFY_REACH * long;
        let (none, most) = magnified_at(0.0, long, reach, much);
        assert_eq!(none, 0.0);
        assert!(most > 1.55 && most < 1.6, "{most}");
        let (far, scale) = magnified_at(500.0, long, reach, much);
        assert_eq!(scale, 1.0);
        assert!((far - much * reach / 2.0).abs() < 0.01);
        // Side by side: each ends where the next begins, all along.
        let mut at = -200.0;
        while at < 200.0 {
            let (one_aside, one) = magnified_at(at, long, reach, much);
            let (next_aside, next) = magnified_at(at + long, long, reach, much);
            let one_end = at + one_aside + long * one / 2.0;
            let next_start = at + long + next_aside - long * next / 2.0;
            assert!(
                (one_end - next_start).abs() < 0.01,
                "{one_end} {next_start} at {at}"
            );
            at += long / 3.0;
        }
        // (Mirrored on the other side.)
        let (left, _) = magnified_at(-20.0, long, reach, much);
        let (right, _) = magnified_at(20.0, long, reach, much);
        assert!((left + right).abs() < 0.001);
    }

    /// With magnification on, the button under the pointer grows as far as
    /// the panel's thickness lets it, and shrinks back when it goes; with
    /// it off, or less motion, nothing grows.
    #[test]
    fn a_tall_panels_buttons_grow_under_the_pointer() {
        let monitor = serde_json::json!({
            "is_focused": true, "workspace": {"id": 1}, "workspaces": [
                {"id": 1, "name": "1", "detailed_windows": [
                    {"window_id": 1, "title": "One", "class": "one"},
                    {"window_id": 2, "title": "Two", "class": "two"},
                    {"window_id": 3, "title": "Three", "class": "three"},
                ]},
            ]
        });
        let scale_of = |bench: &Bench, id: u64| {
            let layer = egui::LayerId::new(
                egui::Order::Middle,
                egui::Id::unique(("gevrek-task", format!("window:{id}#0"))),
            );
            bench
                .context
                .layer_transform_to_global(layer)
                // (One that is not moved has no transform at all.)
                .map_or(1.0, |transform| transform.scaling)
        };
        let mut bench = Bench::new(view_of(&monitor), Vec::new());
        bench.bar.task_grouping = TaskGrouping::Never;
        bench.size = egui::vec2(800.0, 64.0);
        let two = bench.find("Two");
        let hover = |bench: &mut Bench| {
            for _ in 0..20 {
                bench.frame(moved_to(two.center()));
            }
        };
        hover(&mut bench);
        assert_eq!(scale_of(&bench, 2), 1.0, "off unless asked for");
        bench.bar.magnify = 60;
        hover(&mut bench);
        let grown = scale_of(&bench, 2);
        assert!(grown > 1.5 && grown <= 1.6, "{grown}");
        let beside = scale_of(&bench, 1);
        assert!(beside > 1.0 && beside < grown, "{beside}");
        // As far as the panel lets it: one as thin as its buttons, a
        // little.
        bench.size = egui::vec2(800.0, 36.0);
        hover(&mut bench);
        assert!(scale_of(&bench, 2) < 1.35, "{}", scale_of(&bench, 2));
        // Gone, it shrinks back.
        for _ in 0..20 {
            bench.frame(moved_to(egui::pos2(-50.0, -50.0)));
        }
        assert_eq!(scale_of(&bench, 2), 1.0);
        // With less motion: not at all.
        bench.size = egui::vec2(800.0, 64.0);
        bench
            .context
            .all_styles_mut(|style| style.animation_time = 0.0);
        hover(&mut bench);
        assert_eq!(scale_of(&bench, 2), 1.0);
    }

    /// What a button shows besides its windows: its windows' badges and
    /// its program's joined, what its program plays (by the program's
    /// file), and attention where a window or the program asks; said in
    /// words too.
    #[test]
    fn a_button_shows_its_programs_badges_sound_and_attention() {
        use gevrek_system::badges::{Badge, Progress, ProgressState};
        let mut editor = task_of(1, "org.gnome.TextEditor", "editor");
        editor.facts.exe = "/usr/bin/gnome-text-editor".into();
        let mut other = task_of(2, "org.gnome.TextEditor", "editor");
        other.facts.exe = "/usr/bin/gnome-text-editor".into();
        let mut lively = Lively::default();
        lively.windows.insert(
            1,
            Badge {
                progress: Some(Progress {
                    part: Some(0.4),
                    state: ProgressState::Going,
                }),
                ..Badge::default()
            },
        );
        lively.programs.insert(
            "org.gnome.texteditor".into(),
            Badge {
                count: Some(3),
                ..Badge::default()
            },
        );
        lively.sounds = vec![
            Sound {
                id: 70,
                program: "gnome-text-editor".into(),
                muted: true,
            },
            Sound {
                id: 71,
                program: "firefox".into(),
                muted: false,
            },
        ];
        let extra = Extra::of(&lively, None, &[&editor, &other]);
        assert_eq!(extra.badge.count, Some(3));
        assert_eq!(
            extra.badge.progress.and_then(|progress| progress.part),
            Some(0.4)
        );
        assert_eq!(
            (extra.sounds.clone(), extra.muted, extra.urgent),
            (vec![70], true, false)
        );
        assert_eq!(extra.words(), " (3 new, 40% done, muted)");
        other.urgent = true;
        let extra = Extra::of(&lively, None, &[&editor, &other]);
        assert!(extra.urgent);
        assert!(extra.words().contains("asks for attention"));
        // By its pin's key, with no window: the program's badge alone.
        let pinned = Extra::of(&lively, Some("org.gnome.TextEditor.desktop"), &[]);
        assert_eq!((pinned.badge.count, pinned.sounds.len()), (Some(3), 0));
        assert_eq!(Extra::of(&Lively::default(), None, &[&editor]).words(), "");
        assert_eq!(
            program_file(r"C:\Program Files\Mozilla\FIREFOX.EXE"),
            "firefox"
        );
    }

    /// The hint of a button says what it shows; a press on its speaker
    /// mutes what its program plays and presses nothing else.
    #[test]
    fn a_buttons_speaker_mutes_its_program_and_its_hint_says_what_it_shows() {
        let monitor = serde_json::json!({
            "is_focused": true, "workspace": {"id": 1}, "workspaces": [
                {"id": 1, "name": "1", "detailed_windows": [
                    {"window_id": 1, "title": "Song", "class": "player", "exe": "/usr/bin/player"},
                    {"window_id": 2, "title": "Chat", "class": "chat", "is_urgent": true},
                ]},
            ]
        });
        let mut bench = Bench::new(view_of(&monitor), Vec::new());
        bench.bar.task_grouping = TaskGrouping::Never;
        bench.lively.sounds = vec![Sound {
            id: 9,
            program: "player".into(),
            muted: false,
        }];
        let song = bench.find("Song");
        let chat = bench.find("Chat");
        let hint_of = |bench: &mut Bench, place: egui::Rect| {
            for _ in 0..40 {
                let asked = bench.frame(moved_to(place.center()));
                if let Some((_, said)) = asked.hint {
                    bench.frame(moved_to(egui::pos2(-50.0, -50.0)));
                    return said;
                }
            }
            panic!("no hint");
        };
        assert_eq!(hint_of(&mut bench, song), "Song (playing sound)");
        assert_eq!(hint_of(&mut bench, chat), "Chat (asks for attention)");
        // Its speaker, in its upper corner.
        let speaker = song.left_top() + egui::vec2(8.0, 7.0);
        bench.frame(moved_to(speaker));
        bench.frame(button(speaker, true));
        let asked = bench.frame(button(speaker, false));
        assert_eq!(asked.mute, Some(vec![9]));
        assert_eq!(asked.go, None);
        // Elsewhere on it: the window.
        bench.frame(moved_to(song.center()));
        bench.frame(button(song.center(), true));
        let asked = bench.frame(button(song.center(), false));
        assert_eq!((asked.mute, asked.go), (None, Some(1)));
    }

    /// A button's menu has its program's own lines first: its actions,
    /// its recent files under a line that says so, what it plays; then
    /// mute, and closing all its windows where it has several.
    #[test]
    fn a_buttons_menu_has_its_programs_actions_files_and_player() {
        use crate::pins::Start;
        let monitor = serde_json::json!({
            "is_focused": true, "workspace": {"id": 1}, "workspaces": [
                {"id": 1, "name": "1", "detailed_windows": [
                    {"window_id": 1, "title": "Mail", "class": "mail"},
                ]},
            ]
        });
        let view = view_of(&monitor);
        let target = TaskTarget {
            window: Some(1),
            pin: None,
        };
        let jump = Jump {
            actions: vec![(
                "Write a message".into(),
                vec!["mail".into(), "--compose".into()],
            )],
            recent: vec![gevrek_system::recent::Recent {
                path: "/home/ada/notes.txt".into(),
                name: "notes.txt".into(),
            }],
            playing: Some(("A song  ·  Someone".into(), true)),
            extra: Extra {
                sounds: vec![4],
                ..Extra::default()
            },
            windows: vec![1, 5],
            own_list: true,
        };
        let lines = task_lines(&view, &target, &[], "", false, &jump).unwrap();
        let said: Vec<(TaskAction, &str, bool)> = lines
            .iter()
            .map(|line| (line.action, line.words.as_str(), line.live))
            .collect();
        assert_eq!(
            said[..8],
            [
                (TaskAction::Action, "Write a message", true),
                (TaskAction::Heading, "Recent", false),
                (TaskAction::Recent, "notes.txt", true),
                (TaskAction::Heading, "A song  ·  Someone", false),
                (TaskAction::Media, "Pause", true),
                (TaskAction::Media, "Next", true),
                (TaskAction::Media, "Previous", true),
                (TaskAction::Mute, "Mute", true),
            ]
        );
        assert_eq!(
            said.last(),
            Some(&(TaskAction::CloseAll, "Close all 2 windows", true))
        );
        // (A display's own pins can be the panel's again.)
        let on_display = task_lines(&view, &target, &[], "main@DP-2", false, &jump).unwrap();
        let share = on_display
            .iter()
            .find(|line| line.action == TaskAction::SharePins)
            .expect("the line to share the pins");
        assert!(share
            .command
            .as_deref()
            .is_some_and(|command| command.contains("\"reset\"")));
        assert_eq!(
            lines[0].doing,
            Some(Doing::Start(Start::Command {
                exec: vec!["mail".into(), "--compose".into()],
                cwd: None
            }))
        );
        assert_eq!(
            lines[2].doing,
            Some(Doing::Start(Start::Open("/home/ada/notes.txt".into())))
        );
        assert_eq!(lines[7].doing, Some(Doing::Mute(vec![4])));
        assert_eq!(lines.last().unwrap().doing, Some(Doing::Close(vec![1, 5])));
        // A player is a program's by its file or its name.
        assert!(plays_for(
            "firefox.instance_1_23",
            "Firefox",
            "/usr/lib/firefox/firefox"
        ));
        assert!(plays_for("Spotify", "Spotify", r"C:\Users\a\Spotify.exe"));
        assert!(plays_for(
            "chrome",
            "Google Chrome",
            r"C:\Program Files\Google\chrome.exe"
        ));
        assert!(!plays_for("spotify", "Firefox", "/usr/lib/firefox/firefox"));
        assert!(!plays_for("", "Firefox", "firefox"));
    }

    /// A pin taken and put down past another stands there; one let go off
    /// the panel is taken off; with the pins locked, neither.
    #[test]
    fn a_pin_is_carried_to_another_place_or_off_the_panel() {
        let pins = vec![
            pinned("org.web", "Web"),
            pinned("org.mail", "Mail"),
            pinned("org.files", "Files"),
        ];
        let mut bench = Bench::new(View::default(), pins);
        let web = bench.find("Web.");
        let files = bench.find("Files.");
        let asked = bench.drag(web.center(), files.center() + egui::vec2(6.0, 0.0));
        let moved: Vec<_> = asked
            .iter()
            .filter_map(|asked| asked.slot_moved.clone())
            .collect();
        assert_eq!(
            moved,
            [("pin:org.web".to_string(), "pin:org.files".to_string())]
        );
        // (While it is carried, nothing under it says a word.)
        assert!(asked[4..12].iter().all(|asked| asked.hint.is_none()));
        // Off the panel: let go, it is taken off, and says so before.
        let mail = bench.find("Mail.");
        let asked = bench.drag(mail.center(), mail.center() + egui::vec2(0.0, -60.0));
        let unpinned: Vec<_> = asked
            .iter()
            .filter_map(|asked| asked.unpin.clone())
            .collect();
        assert_eq!(unpinned, ["org.mail"]);
        assert!(asked.iter().any(|asked| asked
            .hint
            .as_ref()
            .is_some_and(|(_, said)| said == "Let go to unpin Mail")));
        assert!(asked.iter().all(|asked| asked.slot_moved.is_none()));
        // Locked: it stays.
        bench.locked = true;
        let asked = bench.drag(web.center(), files.center() + egui::vec2(6.0, 0.0));
        assert!(asked
            .iter()
            .all(|asked| asked.slot_moved.is_none() && asked.unpin.is_none()));
        let asked = bench.drag(mail.center(), mail.center() + egui::vec2(0.0, -60.0));
        assert!(asked.iter().all(|asked| asked.unpin.is_none()));
    }

    /// A window's button put down among the pins pins its program there;
    /// put down among the other windows, it takes its place there.
    #[test]
    fn a_windows_button_put_down_among_the_pins_is_pinned_there() {
        let monitor = serde_json::json!({
            "is_focused": true, "workspace": {"id": 1}, "workspaces": [
                {"id": 1, "name": "1", "detailed_windows": [
                    {"window_id": 1, "title": "Editor", "class": "editor"},
                    {"window_id": 2, "title": "Terminal", "class": "term"},
                ]},
            ]
        });
        let pins = vec![pinned("org.web", "Web"), pinned("org.mail", "Mail")];
        let mut bench = Bench::new(view_of(&monitor), pins);
        let web = bench.find("Web.");
        let mail = bench.find("Mail.");
        let terminal = bench.find("Terminal");
        let editor = bench.find("Editor");
        let asked = bench.drag(
            terminal.center(),
            (web.center() + mail.center().to_vec2()) / 2.0,
        );
        let pinned: Vec<_> = asked
            .iter()
            .filter_map(|asked| asked.window_pinned.clone())
            .collect();
        assert_eq!(
            pinned,
            [(
                2,
                PinPlace {
                    before: Some("org.mail".to_string())
                }
            )]
        );
        assert!(asked.iter().all(|asked| asked.slot_moved.is_none()));
        // Among the windows: their order.
        let asked = bench.drag(
            terminal.center(),
            editor.left_center() - egui::vec2(10.0, 0.0),
        );
        let moved: Vec<_> = asked
            .iter()
            .filter_map(|asked| asked.slot_moved.clone())
            .collect();
        assert_eq!(moved, [("window:2".to_string(), "window:1".to_string())]);
        assert!(asked.iter().all(|asked| asked.window_pinned.is_none()));
    }

    /// Something another program drags over the panel opens a place among
    /// the pins where it would be pinned, and the panel says where; not
    /// where the pins are locked or the panel shows none.
    #[test]
    fn what_is_dragged_over_the_panel_opens_a_place_among_the_pins() {
        let pins = vec![pinned("org.web", "Web"), pinned("org.mail", "Mail")];
        let mut bench = Bench::new(View::default(), pins);
        let web = bench.find("Web.");
        let mail = bench.find("Mail.");
        let over = |bench: &mut Bench, at: egui::Pos2| {
            let mut asked = Asked::default();
            for _ in 0..3 {
                asked = bench.frame(Frame {
                    events: Vec::new(),
                    drop_over: Some(at),
                });
            }
            asked.pin_drop
        };
        let before = |key: &str| {
            Some(PinPlace {
                before: Some(key.to_string()),
            })
        };
        assert_eq!(over(&mut bench, web.left_center()), before("org.web"));
        for _ in 0..3 {
            bench.frame(at_rest());
        }
        assert_eq!(over(&mut bench, mail.left_center()), before("org.mail"));
        // (Where it opened, what stood there moved aside: the pointer is
        // now over the place that opened.)
        assert_eq!(over(&mut bench, mail.left_center()), before("org.mail"));
        for _ in 0..3 {
            bench.frame(at_rest());
        }
        assert_eq!(
            over(&mut bench, egui::pos2(780.0, 18.0)),
            Some(PinPlace { before: None })
        );
        // The place that opened moves what stands after it.
        assert_eq!(bench.frame(at_rest()).pin_drop, None);
        bench.locked = true;
        assert_eq!(over(&mut bench, web.left_center()), None);
        bench.locked = false;
        bench.bar.pins = String::new();
        bench.pins.clear();
        assert_eq!(over(&mut bench, egui::pos2(100.0, 18.0)), None);
    }

    #[test]
    fn a_value_on_its_way_slows_down_and_arrives() {
        let mut tween = Tween::at(0.0);
        assert!(!tween.moving(0.0, TASK_SLIDE));
        tween.toward(100.0, 1.0, TASK_SLIDE);
        assert!(tween.moving(1.0, TASK_SLIDE));
        let early = tween.value(1.0 + TASK_SLIDE as f64 * 0.25, TASK_SLIDE);
        let late = tween.value(1.0 + TASK_SLIDE as f64 * 0.75, TASK_SLIDE);
        // (More of the way in the first quarter than in the last.)
        assert!(
            early > 25.0 && late > early && 100.0 - late < 25.0,
            "{early} {late}"
        );
        assert_eq!(tween.value(2.0, TASK_SLIDE), 100.0);
        assert!(!tween.moving(2.0, TASK_SLIDE));
        // Turned on its way: from where it is.
        tween.toward(0.0, 2.0 + 0.05, TASK_SLIDE);
        assert_eq!(tween.value(2.05, TASK_SLIDE), 100.0);
        // Less motion: there at once.
        assert_eq!(tween.value(2.05, 0.0), 0.0);
        assert_eq!(ease(0.0), 0.0);
        assert_eq!(ease(1.0), 1.0);
    }

    /// A pinned program that does not run is a button of its own on the
    /// taskbar, and a press on it asks for it to be started.
    #[test]
    fn a_press_on_a_pinned_program_starts_it() {
        let bar = PanelProfile {
            left: vec![PanelModule::Taskbar],
            right: Vec::new(),
            centre: Vec::new(),
            ..PanelProfile::default()
        };
        let pins = vec![pinned("org.web", "Web"), pinned("org.mail", "Mail")];
        let view = View::default();
        let size = egui::vec2(800.0, 36.0);
        let asked = panel_drawn_pinned(&bar, &view, &pins, size, 3, None);
        assert_eq!(
            asked.slots,
            [
                ("pin:org.web".to_string(), "pin:org.web".to_string()),
                ("pin:org.mail".to_string(), "pin:org.mail".to_string())
            ]
        );
        // Where the second stands: past the taskbar's own button and the
        // first pin, on the panel's left.
        let reach = asked.reach.first().copied().expect("the panel");
        let mut found = None;
        for x in (reach.left() as i32..reach.right() as i32).step_by(4) {
            let at = egui::pos2(x as f32, size.y / 2.0);
            let asked = panel_drawn_pinned(&bar, &view, &pins, size, 6, Some(at));
            if let Some(pin) = asked.open_pin {
                found.get_or_insert(Vec::new()).push(pin);
            }
        }
        let found = found.expect("a pinned program was pressed");
        assert!(found.contains(&"org.web".to_string()), "{found:?}");
        assert!(found.contains(&"org.mail".to_string()), "{found:?}");
        // One that is not installed starts nothing.
        let mut gone = pinned("org.gone", "Gone");
        gone.missing = true;
        for x in (reach.left() as i32..reach.right() as i32).step_by(4) {
            let at = egui::pos2(x as f32, size.y / 2.0);
            let asked =
                panel_drawn_pinned(&bar, &view, std::slice::from_ref(&gone), size, 6, Some(at));
            assert_eq!(asked.open_pin, None);
        }
    }

    fn many_tasks(count: u64) -> Vec<Task> {
        (0..count)
            .map(|id| Task {
                id: id + 1,
                title: format!("window {id} of a program with a long title"),
                class: format!("program-{}", id % 7),
                icon: String::new(),
                focused: id == 3,
                shown: true,
                minimized: false,
                floating: false,
                on_top: false,
                urgent: false,
                facts: Default::default(),
                app: String::new(),
            })
            .collect()
    }

    /// What was reported: with many windows the taskbar's buttons went on
    /// over what stands in the middle of the panel and at its end. They
    /// do not, however many windows there are, wherever on the panel the
    /// taskbar stands, and whatever is set for it.
    #[test]
    fn the_taskbar_keeps_to_its_room_however_many_windows_there_are() {
        use gevrek_model::settings::{PanelEdge, PanelFit, PanelStyle};
        let size = egui::vec2(1100.0, 36.0);
        for count in [0, 1, 4, 13, 40, 300] {
            for grouping in [
                TaskGrouping::Never,
                TaskGrouping::WhenFull,
                TaskGrouping::Always,
            ] {
                for task_width in [0, 150] {
                    for place in 0..3 {
                        for fit in [PanelFit::Full, PanelFit::Content] {
                            let mut bar = PanelProfile {
                                edge: PanelEdge::Top,
                                style: PanelStyle::Islands,
                                fit,
                                task_width,
                                task_grouping: grouping,
                                left: vec![PanelModule::Launcher, PanelModule::Workspaces],
                                centre: vec![PanelModule::Clock],
                                right: vec![
                                    PanelModule::Sound,
                                    PanelModule::Clock,
                                    PanelModule::Power,
                                ],
                                ..Default::default()
                            };
                            match place {
                                0 => bar.left.push(PanelModule::Taskbar),
                                1 => bar.centre.insert(0, PanelModule::Taskbar),
                                _ => bar.right.insert(0, PanelModule::Taskbar),
                            }
                            let mut view =
                                view(&windows_state(), "Monitor ACM2702 (1)").expect("the display");
                            view.tasks = many_tasks(count);
                            let what = format!(
                                "{count} windows, {grouping:?}, {task_width} wide, in group {place}, {fit:?}"
                            );
                            let reach = panel_drawn(&bar, &view, size, 8, None).reach;
                            // (It has come to rest: a frame more is the same.)
                            let again = panel_drawn(&bar, &view, size, 9, None).reach;
                            assert_eq!(reach, again, "{what}");
                            assert_eq!(reach.len(), 3, "{what}: {reach:?}");
                            // What stands in a piece, without the room
                            // around it.
                            let beyond = bar.padding as f32;
                            let mut pieces: Vec<(f32, f32)> = reach
                                .iter()
                                .map(|piece| (piece.left() + beyond, piece.right() - beyond))
                                .collect();
                            pieces.sort_by(|one, other| one.0.total_cmp(&other.0));
                            assert!(pieces[0].0 >= -0.5, "{what}: {pieces:?}");
                            assert!(pieces[2].1 <= size.x + 0.5, "{what}: {pieces:?}");
                            for pair in pieces.windows(2) {
                                assert!(pair[0].1 <= pair[1].0 + 0.5, "{what}: {pieces:?}");
                            }
                        }
                    }
                }
            }
        }
    }

    /// Windows there is no room for are behind a button of their own: a
    /// press on it asks for the list of them, and of no others.
    #[test]
    fn the_windows_without_room_are_listed_by_a_button_of_their_own() {
        use gevrek_model::settings::PanelEdge;
        let size = egui::vec2(700.0, 36.0);
        let bar = PanelProfile {
            edge: PanelEdge::Top,
            task_grouping: TaskGrouping::Never,
            left: vec![PanelModule::Taskbar],
            centre: Vec::new(),
            right: vec![PanelModule::Power],
            ..Default::default()
        };
        let mut view = view(&windows_state(), "Monitor ACM2702 (1)").expect("the display");
        view.tasks = many_tasks(60);
        // Its button is the last of the taskbar: found from the panel's
        // end, where the power's button stands before it.
        let mut listed = None;
        for from_end in (30..160).step_by(6) {
            let at = egui::pos2(size.x - from_end as f32, size.y / 2.0);
            let asked = panel_drawn(&bar, &view, size, 8, Some(at));
            if let Some((_, windows)) = asked.task_menu {
                listed = Some(windows);
                break;
            }
        }
        let listed = listed.expect("a button for the windows without room");
        assert!(!listed.is_empty() && listed.len() < 60, "{listed:?}");
        // (The last ones, in their order.)
        let last: Vec<u64> = (61 - listed.len() as u64..=60).collect();
        assert_eq!(listed, last);
        assert_eq!(tasks_of_ids(&view, &listed).len(), listed.len());
        // With the windows of a program together there is room for all:
        // a press on a program's button lists its windows.
        let bar = PanelProfile {
            task_grouping: TaskGrouping::WhenFull,
            ..bar
        };
        let mut listed = None;
        for from_start in (50..200).step_by(6) {
            let at = egui::pos2(from_start as f32, size.y / 2.0);
            let asked = panel_drawn(&bar, &view, size, 8, Some(at));
            if let Some((_, windows)) = asked.task_menu {
                listed = Some(windows);
                break;
            }
        }
        let listed = listed.expect("a program's button");
        assert!(listed.len() >= 8, "{listed:?}");
        let program = |id: &u64| (id - 1) % 7;
        assert!(
            listed.iter().all(|id| program(id) == program(&listed[0])),
            "{listed:?}"
        );
    }

    /// A window the person minimized is read from the state as such, in
    /// its place among the others, on the shown workspace and in the list
    /// of every workspace's.
    #[test]
    fn a_minimized_window_is_a_task_that_says_so() {
        let monitor = serde_json::json!({
            "workspace": {"id": 2},
            "workspaces": [
                {"id": 1, "name": "1", "detailed_windows": [
                    {"window_id": 7, "title": "away", "is_minimized": true}]},
                {"id": 2, "name": "2", "detailed_windows": [
                    {"window_id": 1, "title": "editor", "is_focused": true},
                    {"window_id": 2, "title": "notes", "is_minimized": true},
                    {"window_id": 3, "title": "mail"}]},
            ]
        });
        let view = view_of(&monitor);
        let flags: Vec<(u64, bool)> = view
            .tasks
            .iter()
            .map(|task| (task.id, task.minimized))
            .collect();
        assert_eq!(flags, [(1, false), (2, true), (3, false)]);
        let away = view
            .all_tasks
            .iter()
            .find(|task| task.id == 7)
            .expect("listed");
        assert!(away.minimized && !away.shown);
        // (The list under a button has it as the view does.)
        assert!(tasks_of_ids(&view, &[2])[0].minimized);
    }

    /// A minimized window's button is hollow: a line around it in place
    /// of the fill, its picture faded, never the accent's line; the
    /// pointer over it fills it a little. The others are as they were.
    #[test]
    fn a_minimized_windows_button_is_hollow() {
        let (text, accent) = (egui::Color32::WHITE, egui::Color32::from_rgb(64, 224, 208));
        let resting = task_look(text, accent, false, false, true);
        assert_eq!(resting.fill, egui::Color32::TRANSPARENT);
        assert!(resting.outline.is_some() && !resting.keys_line);
        assert!(resting.picture.a() < 255, "its picture is faded");
        let hovered = task_look(text, accent, true, false, true);
        assert_ne!(hovered.fill, egui::Color32::TRANSPARENT);
        // (Even were it told to have the keyboard, nothing of it is seen.)
        assert!(!task_look(text, accent, false, true, true).keys_line);
        for (hovered, has_keys) in [(false, false), (true, false), (false, true), (true, true)] {
            let look = task_look(text, accent, hovered, has_keys, false);
            assert!(look.outline.is_none() && look.fill != egui::Color32::TRANSPARENT);
            assert_eq!(look.keys_line, has_keys);
            assert_eq!(look.picture, egui::Color32::WHITE);
        }
        // Its words and its line stand out seven to one in the
        // high-contrast palettes: white on black, and black on white.
        for (ink, ground) in [
            (egui::Color32::WHITE, egui::Color32::BLACK),
            (egui::Color32::BLACK, egui::Color32::WHITE),
        ] {
            let faded = ink.gamma_multiply(MINIMIZED_INK);
            let seen = blend(faded, ground);
            assert!(
                theme::contrast(seen, ground) >= 7.0,
                "{ink:?} on {ground:?}"
            );
        }
    }

    /// A colour with some of it see-through, as it is seen over `ground`.
    fn blend(colour: egui::Color32, ground: egui::Color32) -> egui::Color32 {
        let over = colour.a() as f32 / 255.0;
        let mix = |front: u8, back: u8| {
            // (Premultiplied: what is in front is already as strong as
            // it is see-through.)
            (front as f32 + back as f32 * (1.0 - over))
                .round()
                .min(255.0) as u8
        };
        egui::Color32::from_rgb(
            mix(colour.r(), ground.r()),
            mix(colour.g(), ground.g()),
            mix(colour.b(), ground.b()),
        )
    }

    /// A press on a minimized window's button asks for it to be given the
    /// keyboard: the window manager brings it back for that.
    #[test]
    fn a_press_on_a_minimized_windows_button_brings_it_back() {
        use gevrek_model::settings::PanelEdge;
        let size = egui::vec2(700.0, 36.0);
        let bar = PanelProfile {
            edge: PanelEdge::Top,
            task_grouping: TaskGrouping::Never,
            left: vec![PanelModule::Taskbar],
            centre: Vec::new(),
            right: vec![PanelModule::Power],
            ..Default::default()
        };
        let mut view = view(&windows_state(), "Monitor ACM2702 (1)").expect("the display");
        view.tasks = vec![Task {
            minimized: true,
            floating: false,
            on_top: false,
            urgent: false,
            facts: Default::default(),
            app: String::new(),
            ..many_tasks(1).remove(0)
        }];
        let mut went = None;
        for from_start in (30..200).step_by(6) {
            let at = egui::pos2(from_start as f32, size.y / 2.0);
            let asked = panel_drawn(&bar, &view, size, 8, Some(at));
            if asked.go.is_some() {
                went = asked.go;
                break;
            }
        }
        assert_eq!(went, Some(1), "a press on its button");
        let command: serde_json::Value = serde_json::from_str(&go_to_window(1)).expect("a command");
        assert_eq!(command["command"], "focus_window");
        assert_eq!(command["selector"]["value"], 1);
        let parsed: gevrek_model::command::DispatchCommand =
            serde_json::from_value(command).expect("the window manager reads it");
        assert!(matches!(
            parsed,
            gevrek_model::command::DispatchCommand::FocusWindow { .. }
        ));
    }

    /// The windows of a program stand under one button with a minimized
    /// one among them, in its place; a press on it lists them all.
    #[test]
    fn a_minimized_window_is_counted_with_its_programs_others() {
        let mut tasks = many_tasks(14);
        tasks[7].minimized = true;
        let buttons = task_buttons(&tasks, TaskGrouping::Always, false);
        let group = buttons
            .iter()
            .find(|button| button.iter().any(|task| task.minimized))
            .expect("its program's button");
        let ids: Vec<u64> = group.iter().map(|task| task.id).collect();
        assert_eq!(
            ids,
            [1, 8],
            "with the other window of its program, in its place"
        );
        assert!(
            !group.iter().all(|task| task.minimized),
            "the button itself is not hollow"
        );
    }

    /// A panel drawn into a picture, to be looked at while it is worked
    /// on:
    ///
    ///     GEVREK_LOOK_OUT=panel.png cargo test -p gevrek-shell     ///         the_panel_is_drawn_to_be_looked_at -- --ignored
    ///
    /// `GEVREK_LOOK=left` (or `right`, `bottom`) for another edge,
    /// `GEVREK_LOOK_STYLE=islands` (or `bare`), `GEVREK_LOOK_HEIGHT=44`
    /// for how thick it is, `GEVREK_LOOK_SIZE=1600x900` for the display,
    /// `GEVREK_LOOK_WINDOWS=40` for so many windows on the taskbar.
    #[test]
    #[ignore = "draws a picture to look at: GEVREK_LOOK_OUT=<file>"]
    fn the_panel_is_drawn_to_be_looked_at() {
        use gevrek_model::settings::{PanelEdge, PanelStyle};
        let said = |name: &str| std::env::var(name).ok().filter(|text| !text.is_empty());
        let out =
            std::path::PathBuf::from(said("GEVREK_LOOK_OUT").expect("GEVREK_LOOK_OUT: a file"));
        let edge = match said("GEVREK_LOOK").as_deref() {
            Some("left") => PanelEdge::Left,
            Some("right") => PanelEdge::Right,
            Some("bottom") => PanelEdge::Bottom,
            _ => PanelEdge::Top,
        };
        let style = match said("GEVREK_LOOK_STYLE").as_deref() {
            Some("islands") => PanelStyle::Islands,
            Some("bare") => PanelStyle::Bare,
            _ => PanelStyle::Bar,
        };
        let display = said("GEVREK_LOOK_SIZE")
            .and_then(|text| {
                let (wide, high) = text.split_once('x')?;
                Some((
                    wide.trim().parse::<u32>().ok()?,
                    high.trim().parse::<u32>().ok()?,
                ))
            })
            .unwrap_or((1600, 900));
        let mut bar = PanelProfile {
            edge,
            style,
            left: vec![
                PanelModule::Launcher,
                PanelModule::Workspaces,
                PanelModule::Layout,
                PanelModule::Taskbar,
            ],
            centre: vec![PanelModule::Title],
            right: vec![
                PanelModule::Stats,
                PanelModule::Keyboard,
                PanelModule::Network,
                PanelModule::Sound,
                PanelModule::Brightness,
                PanelModule::Battery,
                PanelModule::Notifications,
                PanelModule::ControlCentre,
                PanelModule::Clock,
                PanelModule::Power,
            ],
            ..Default::default()
        };
        if let Some(height) = said("GEVREK_LOOK_HEIGHT").and_then(|text| text.parse().ok()) {
            bar.height = height;
        }
        // (`GEVREK_LOOK_EXTRAS=1`: the later modules too, with something
        // to show.)
        let extras = Extras {
            load: Some(gevrek_system::status::Load {
                processor: 12,
                memory: 48,
            }),
            gpu: Some(gevrek_system::gpu::Gpu {
                busy: 37,
                memory: Some(31),
                temperature: Some(61),
            }),
            playing: Some(("Gymnopédie No. 1 — Erik Satie".to_string(), true)),
            custom: [("custom".to_string(), "21 °C".to_string().into())].into(),
            remote: 2,
            programs: crate::programs::tests::some(),
        };
        if said("GEVREK_LOOK_EXTRAS").is_some() {
            bar.left = vec![
                PanelModule::Launcher,
                PanelModule::Workspaces,
                PanelModule::Separator,
                PanelModule::Media,
            ];
            bar.right = vec![
                PanelModule::Custom,
                PanelModule::Load,
                PanelModule::Gpu,
                PanelModule::RemoteWindows,
                PanelModule::Programs,
                PanelModule::Map,
                PanelModule::Separator,
                PanelModule::Sound,
                PanelModule::Clock,
            ];
        }
        // (`GEVREK_LOOK_TEXT=stacked` or `signs`: how words are written
        // down a side.)
        bar.side_text = match said("GEVREK_LOOK_TEXT").as_deref() {
            Some("stacked") => gevrek_model::settings::SideText::Stacked,
            Some("signs") => gevrek_model::settings::SideText::Signs,
            _ => gevrek_model::settings::SideText::Rotated,
        };
        // (`GEVREK_LOOK_FONT=Inter,130`: the workspaces in this font, so
        // large in percent.)
        if let Some(text) = said("GEVREK_LOOK_FONT") {
            let (font, size) = text.split_once(',').unwrap_or((&text, "100"));
            let look = gevrek_model::settings::ModuleLook {
                font: font.to_string(),
                size: size.trim().parse().expect("a size in percent"),
                ..Default::default()
            };
            bar.looks.insert("workspaces".to_string(), look);
        }
        // (`GEVREK_LOOK_NOTCH=50,885,1131`: beside a notch so high, from
        // there to there.)
        let mut camera = None;
        if let Some(notch) = said("GEVREK_LOOK_NOTCH") {
            let numbers: Vec<f32> = notch
                .split(',')
                .filter_map(|one| one.parse().ok())
                .collect();
            if let &[height, from, to] = numbers.as_slice() {
                bar = bar.at_notch(height as u32);
                camera = Some((from, to));
            }
        }
        let thick = bar.height.clamp(16, 200);
        let size = if edge.is_upright() {
            (thick, display.1)
        } else {
            (display.0, thick)
        };
        let tab = |name: &str, shown: bool, windows: usize| Tab {
            name: name.to_string(),
            label: name.to_string(),
            configured: true,
            shown,
            windows,
            urgent: false,
        };
        let task = |id: u64, title: &str, focused: bool| Task {
            id,
            title: title.to_string(),
            class: String::new(),
            icon: String::new(),
            focused,
            shown: true,
            minimized: false,
            floating: false,
            on_top: false,
            urgent: false,
            facts: Default::default(),
            app: String::new(),
        };
        let view = View {
            map: Some(crate::canvas_map::tests::some()),
            tabs: vec![
                tab("1", false, 2),
                tab("Web", true, 3),
                tab("3", false, 0),
                tab("Mail", false, 1),
            ],
            layout: "dwindle".to_string(),
            floating: false,
            title: "panel.rs - gevrek - a title that goes on for a while".to_string(),
            focused: true,
            place: gevrek_model::settings::DisplayRef::named("DP-1"),
            tasks: match said("GEVREK_LOOK_WINDOWS").and_then(|text| text.parse::<u64>().ok()) {
                Some(count) => many_tasks(count),
                None => vec![
                    task(1, "Terminal", false),
                    task(2, "Firefox", true),
                    task(3, "Files", false),
                    Task {
                        minimized: true,
                        floating: false,
                        on_top: false,
                        urgent: false,
                        facts: Default::default(),
                        app: String::new(),
                        ..task(4, "Notes (minimized)", false)
                    },
                ],
            },
            all_tasks: Vec::new(),
            camera,
        };
        let system = SystemView {
            volume: Some((62, false)),
            battery: Some(gevrek_system::status::Battery {
                percent: 78,
                charging: false,
            }),
            network: Some(gevrek_system::status::Network {
                connected: true,
                wireless: true,
                name: "Home".to_string(),
            }),
            brightness: Some(70),
            privacy: Default::default(),
        };
        let keyboard = KeyboardLayout {
            short: "tr".to_string(),
            name: "Turkish".to_string(),
            index: 0,
            count: 2,
        };
        let mut painter = gevrek_ui::picture::Painter::sized(size)
            .expect("a graphics device that computes on the processor");
        let context = egui::Context::default();
        let settings = gevrek_ui::Settings::default();
        theme::install_fonts(&context, false);
        let palette = settings.resolve(egui::Theme::Dark, egui::Color32::from_rgb(64, 224, 208));
        theme::apply(&context, &palette, &settings);
        let mut pixels = Vec::new();
        for step in 0..4 {
            pixels = painter.frame_of(&context, 10.0 + f64::from(step) * 0.4, Vec::new(), |ui| {
                draw(
                    ui,
                    &Shown {
                        bar: &bar,
                        shadow: None,
                        icon_tint: None,
                        view: &view,
                        accent: egui::Color32::from_rgb(64, 224, 208),
                        quiet: false,
                        notices: 0,
                        mode: "",
                        recording: false,
                        sharing: false,
                        privacy: None,
                        output: "DP-1",
                        tray: &[],
                        system: &system,
                        keyboard: Some(&keyboard),
                        extras: &extras,
                        slide: 0.0,
                        editing: false,
                        pins: &[],
                        order: &[],
                        pins_locked: false,
                        drop_over: None,
                        numbers: false,
                        keys: false,
                        lively: &Lively::default(),
                    },
                    None,
                );
            });
        }
        painter.save(&pixels, &out).expect("the picture is written");
        println!("drawn: {}", out.display());
    }

    #[test]
    fn beside_a_notch_nothing_stands_under_the_camera() {
        // A MacBook Pro 14" at one and a half: the state's own words.
        let monitor = serde_json::json!({
            "scale": 1.5, "notch": {"height": 74, "left": 1328, "width": 368}
        });
        let notch = notch_of(&monitor).expect("a notch");
        assert_eq!(notch.height, 50);
        assert!((notch.from - 885.33).abs() < 0.1 && (notch.to - 1130.67).abs() < 0.1);
        assert_eq!(notch_of(&serde_json::json!({"scale": 1.5})), None);
        assert_eq!(notch_of(&serde_json::json!({"notch": null})), None);

        let bar = PanelProfile {
            left: vec![PanelModule::Launcher, PanelModule::Workspaces],
            centre: vec![PanelModule::Clock],
            right: vec![PanelModule::Power, PanelModule::ControlCentre],
            ..PanelProfile::default()
        }
        .at_notch(notch.height);
        let pieces = |camera: Option<(f32, f32)>| {
            let view = View {
                camera,
                ..View::default()
            };
            let context = egui::Context::default();
            let mut asked = Asked::default();
            for _ in 0..2 {
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(2016.0, 50.0),
                    )),
                    ..Default::default()
                };
                let mut output = context.run_ui(input, |ui| {
                    asked = draw(
                        ui,
                        &Shown {
                            bar: &bar,
                            shadow: None,
                            icon_tint: None,
                            view: &view,
                            accent: egui::Color32::WHITE,
                            quiet: false,
                            notices: 0,
                            mode: "",
                            recording: false,
                            sharing: false,
                            privacy: None,
                            output: "eDP-1",
                            tray: &[],
                            system: &SystemView::default(),
                            keyboard: None,
                            extras: &Extras::default(),
                            slide: 0.0,
                            editing: true,
                            pins: &[],
                            order: &[],
                            pins_locked: false,
                            drop_over: None,
                            numbers: false,
                            keys: false,
                            lively: &Lively::default(),
                        },
                        None,
                    );
                });
                output.textures_delta.clear();
            }
            asked.pieces
        };
        let under = |stood: &egui::Rect| stood.right() > notch.from && stood.left() < notch.to;
        // Without one the clock is in the middle, where the camera is.
        assert!(pieces(None).iter().any(|(_, _, stood)| under(stood)));
        // With one it stands after it, and before what is at the end.
        let placed = pieces(Some((notch.from, notch.to)));
        assert!(placed.len() >= 4, "{placed:?}");
        assert!(
            !placed.iter().any(|(_, _, stood)| under(stood)),
            "{placed:?}"
        );
        let clock = placed.iter().find(|(side, _, _)| *side == 1).unwrap().2;
        assert!(clock.left() >= notch.to && clock.left() < notch.to + 40.0);
        assert!(placed
            .iter()
            .filter(|(side, _, _)| *side == 2)
            .all(|(_, _, stood)| stood.left() > clock.right()));
    }

    #[test]
    fn a_panel_begins_after_those_down_the_left_that_come_before_it() {
        let panel = |id: &str, edge: PanelEdge| PanelProfile {
            id: id.to_string(),
            edge,
            height: 40,
            margin: 0,
            ..PanelProfile::default()
        };
        let rail = panel("rail", PanelEdge::Left);
        let main = panel("main", PanelEdge::Top);
        assert_eq!(begins_at([&rail, &main], "main"), 40.0);
        assert_eq!(begins_at([&main, &rail], "main"), 0.0);
    }
}
