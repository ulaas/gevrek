//! The launcher and the switcher, and what is chosen in them.

use super::*;

/// Open the launcher, or close it when it is open.
/// The window switcher on its key: up, or (pressed again while it is
/// up without its modifier held) away.
pub(super) fn toggle_switcher(
    state: &Rc<RefCell<State>>,
    output: Option<String>,
    control: &mut Control,
) {
    // Its key again while it is up (the modifier still held, Tab
    // pressed once more: the key is the window manager's, the surface
    // never sees it): on to the next window.
    let open = {
        let mut state = state.borrow_mut();
        state.switcher.as_mut().map(|(id, switcher)| {
            switcher.step(1);
            *id
        })
    };
    if let Some(id) = open {
        control.redraw(id);
        return;
    }
    log::debug!("the switcher is opened");
    let entries = {
        let state = state.borrow();
        let entries = state
            .wm
            .as_ref()
            .map(crate::switcher::entries)
            .unwrap_or_default();
        state.used.order(entries)
    };
    let (width, height) = crate::switcher::size(entries.len());
    let place = Place {
        name: "gevrek-switcher".to_string(),
        edge: Edge::Centre,
        level: Level::Overlay,
        width,
        height,
        reserve: false,
        overhang: 0,
        keyboard: Keyboard::Exclusive,
        margin: 0,
        // (On the display it was asked for on: `crate::panel::On`.)
        output: output.clone(),
    };
    let shared = Rc::clone(state);
    let mut fonts = false;
    let mut icons_seen: std::collections::HashMap<String, egui::TextureHandle> = Default::default();
    let id = control.open(place, move |ui, _| {
        let context = ui.ctx().clone();
        let mut state = shared.borrow_mut();
        let state = &mut *state;
        if !fonts {
            theme::install_fonts_for(&context, &state.settings, gevrek_ui::fonts::Area::Switcher);
            fonts = true;
        }
        let palette = state.settings.resolve(egui::Theme::Dark, state.accent);
        theme::apply(&context, &palette, &state.settings);
        let asked = {
            let Some((_, switcher)) = state.switcher.as_mut() else {
                return Flow::Close;
            };
            let icons = &mut state.icons;
            crate::switcher::draw(ui, &palette, switcher, &mut |context, class| {
                // A window's class is usually its application's icon.
                if let Some(picture) = icons_seen.get(class) {
                    return Some(picture.clone());
                }
                crate::patience::waited(context, || icons.answer(class, 64).map(|_| ()));
                let found = icons.get(class, 64)?;
                let image = egui::ColorImage::from_rgba_unmultiplied(
                    [found.width as usize, found.height as usize],
                    &found.pixels,
                );
                let picture =
                    context.load_texture(class.to_string(), image, egui::TextureOptions::LINEAR);
                icons_seen.insert(class.to_string(), picture.clone());
                Some(picture)
            })
        };
        if let Some(window) = asked.go {
            let command = serde_json::json!({
                "command": "focus_window",
                "selector": {"kind": "handle", "value": window},
            });
            state.link.send(Request::Dispatch(command.to_string()));
        }
        if asked.close {
            state.switcher = None;
            Flow::Close
        } else {
            Flow::Continue
        }
    });
    state.borrow_mut().switcher = Some((id, crate::switcher::Switcher::new(entries)));
    // The pictures of the windows, taken beside the switcher: it is
    // up at once, and shows them when they are there.
    if let Some(sender) = state.borrow().verdicts.clone() {
        let _ = std::thread::Builder::new()
            .name("gevrek-thumbs".to_string())
            .spawn(move || {
                sender.send(Message::Thumbs(crate::thumbs::take_all(640)));
            });
    }
}

/// Do what one of the launcher's tools said.
pub(super) fn carry_out_act(
    state: &mut State,
    act: gevrek_launch::tools::Act,
    setting: gevrek_launch::tools::Setting,
) {
    use crate::launcher::News;
    use gevrek_launch::tools::Act;
    let sender = state.verdicts.clone();
    let say = |title: &str, text: &str| {
        if let Some(sender) = &sender {
            sender.send(Message::Tool(News::Say {
                title: title.to_string(),
                text: text.to_string(),
                stays: false,
            }));
        }
    };
    match act {
        Act::Dispatch(commands) => {
            for command in commands {
                state.link.send(Request::Dispatch(command.to_string()));
            }
        }
        Act::End(end) => {
            let choice = match end {
                "sleep" => crate::power::Choice::Suspend,
                "restart" => crate::power::Choice::Restart,
                _ => crate::power::Choice::ShutDown,
            };
            if let Err(why) = crate::power::ask_machine(choice) {
                say(choice.words(), &why);
            }
        }
        Act::Awake => {
            state.kept_awake = !state.kept_awake;
            if state.awake.is_none() && state.kept_awake {
                match crate::inhibit::start() {
                    Ok(awake) => state.awake = Some(awake),
                    Err(error) => {
                        state.kept_awake = false;
                        say("Keep awake", &error.to_string());
                        return;
                    }
                }
            }
            if let Some(awake) = state.awake.as_mut() {
                awake.set("the launcher", state.kept_awake);
            }
            let says = if state.kept_awake {
                "No sleep and no dark display, until you choose it again"
            } else {
                "The machine may sleep again"
            };
            say("Keep awake", says);
        }
        Act::Forget(text) => {
            if let Some(clipboard) = &state.clipboard {
                clipboard
                    .history
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .forget(text.as_deref());
            }
            if text.is_none() {
                gevrek_system::copied_pictures::forget(None);
            }
        }
        Act::Plain(text) => {
            if let Some(clipboard) = &state.clipboard {
                clipboard.put_plain(&text);
            }
        }
        Act::Picture(id) => {
            let picture = gevrek_system::copied_pictures::of(id);
            if let (Some(clipboard), Some(picture)) = (&state.clipboard, picture) {
                clipboard.put_picture(picture.png.to_vec());
            }
        }
        Act::ForgetPicture(id) => gevrek_system::copied_pictures::forget(Some(id)),
        Act::ReadScreen => {
            if let Some(sender) = state.verdicts.clone() {
                crate::launcher::read_next_picture(setting, move |news| {
                    sender.send(Message::Tool(news));
                });
            }
            let region = serde_json::json!({"command": "shell", "action": "screenshot_region"});
            state.link.send(Request::Dispatch(region.to_string()));
        }
        Act::All(acts) => {
            for act in acts {
                carry_out_act(state, act, setting.clone());
            }
        }
        Act::Confetti => {
            if let Some(sender) = state.verdicts.clone() {
                sender.send(Message::Tool(News::Confetti));
            }
        }
        Act::PutAway => {
            if let Some(sender) = state.verdicts.clone() {
                sender.send(Message::Tool(News::PutAway));
            }
        }
        // (As the portal picks one for an application.)
        Act::PickColour => {
            let Some(sender) = state.verdicts.clone() else {
                return;
            };
            let (answer, answered) = async_channel::bounded(1);
            let ask = crate::portal::ColourAsk { answer };
            sender.send(Message::Portal(crate::portal::Asked::Colour(ask)));
            std::thread::spawn(move || {
                if let Ok(Some((red, green, blue))) = answered.recv_blocking() {
                    let byte = |one: f64| (one.clamp(0.0, 1.0) * 255.0).round() as u8;
                    let (red, green, blue) = (byte(red), byte(green), byte(blue));
                    let colour = format!("#{red:02x}{green:02x}{blue:02x}");
                    sender.send(Message::Tool(News::Copy(colour)));
                }
            });
        }
        Act::Do(job) => {
            if let Some(sender) = state.verdicts.clone() {
                crate::launcher::work(job, setting, move |news| {
                    sender.send(Message::Tool(news));
                });
            }
        }
        // (The rest are a line's own: `Entry::does`.)
        _ => {}
    }
}

/// Carry out the line of the launcher that was chosen; a window that
/// comes of it is to open on the display `shown_on`.
pub(super) fn run_line(
    state: &mut State,
    asked: crate::launcher::Asked,
    setting: gevrek_launch::tools::Setting,
    gamescope: bool,
    shown_on: Option<&str>,
) {
    let Some(mut entry) = asked.run else {
        return;
    };
    // Shift+Enter: inside gamescope, where that is installed
    // (by its command; not over the bus, which would start it
    // outside).
    if asked.in_gamescope && gamescope {
        if let Some(command) = crate::launcher::in_gamescope(&entry.command) {
            entry.command = command;
            entry.activate = None;
        }
    }
    if let Some(act) = entry.act.take() {
        carry_out_act(state, act, setting);
    }
    if let Some(address) = &entry.open {
        let start = crate::pins::Start::Open(address.clone());
        start_pinned(state, start, shown_on);
    }
    // A program of another machine: its window comes here.
    if let (Some((machine, program)), Some(sender)) = (entry.remote.clone(), state.verdicts.clone())
    {
        crate::remote_windows::start(machine, program, move |why| {
            log::warn!("{why}");
            sender.send(Message::NotStarted(why));
        });
    }
    match (&entry.copy, &state.clipboard) {
        (Some(text), Some(clipboard)) => clipboard.put(text),
        (Some(_), None) => {}
        (None, _) => {
            // (Its window is to open on the launcher's display.
            // Not for a window that is there already and is
            // only gone to: no new one comes.)
            if let (Some(output), true) = (shown_on, entry.app.is_some()) {
                let expect = serde_json::json!({"command": "expect_window", "output": output});
                state.link.send(Request::Dispatch(expect.to_string()));
            }
            match &entry.activate {
                // Over the bus where the application wants that;
                // its command where the bus does not answer.
                Some(activation) => {
                    let tell = state.link.teller();
                    let command = entry.command.clone();
                    crate::activate::start(activation.clone(), move || {
                        if !command.is_null() {
                            tell(Request::Dispatch(command.to_string()));
                        }
                    });
                }
                None if entry.command.is_null() => {}
                None => state
                    .link
                    .send(Request::Dispatch(entry.command.to_string())),
            }
        }
    }
    if let (true, Some(sender)) = (asked.paste, state.verdicts.clone()) {
        crate::launcher::paste_soon(move |news| {
            sender.send(Message::Tool(news));
        });
    }
    if let Some(app) = &entry.app {
        let path = crate::launcher::usage_file();
        crate::launcher::Usage::load(&path).bump_for(app, &asked.typed, &path);
    }
}

/// The launcher as it opens: with the programs, the windows, what was
/// copied, and the tools.
pub(super) fn make_launcher(state: &mut State) -> Launcher {
    let terminal = state.terminal.clone();
    // The windows that are open, to switch to by typing.
    let windows = state
        .wm
        .as_ref()
        .map(crate::launcher::open_windows)
        .unwrap_or_default();
    // (Kept from the last time, and read again only where a folder
    // of entries changed: with many applications reading them all
    // took longer than the launcher should take to come up.)
    let apps = state.apps.installed();
    let profile = state
        .running
        .as_ref()
        .map(|(config, _)| config.desktop.shell.launcher.clone())
        .unwrap_or_default();
    let gap = state
        .running
        .as_ref()
        .map_or(0, |(config, _)| config.desktop.layouts.gaps_in);
    Launcher::new(apps, &terminal)
        .configured(profile)
        .with_machines(crate::remote_windows::Programs::of_known_machines())
        .with(
            windows,
            crate::launcher::Usage::load(&crate::launcher::usage_file()),
        )
        .with_copied(
            state
                .clipboard
                .as_ref()
                .map(|clipboard| {
                    clipboard
                        .history
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner())
                        .texts()
                        .to_vec()
                })
                .unwrap_or_default(),
        )
        .with_tools(state.wm.as_ref(), gap, &state.screenshots.folder)
        .with_ways(
            &state
                .running
                .as_ref()
                .map(|(config, _)| config.clone())
                .unwrap_or_default(),
        )
        .still(state.settings.reduce_motion)
}

/// The launcher with a text in it; `run`: the line that text finds
/// first is carried out at once, and the launcher is not seen.
pub(super) fn launch(
    state: &Rc<RefCell<State>>,
    typed: &str,
    run: bool,
    output: Option<String>,
    control: &mut Control,
) {
    if run {
        let mut held = state.borrow_mut();
        let mut launcher = make_launcher(&mut held);
        if let Some(asked) = launcher.first_of(typed) {
            let setting = launcher.setting();
            run_line(&mut held, asked, setting, false, output.as_deref());
            return;
        }
    }
    let open = state.borrow_mut().launcher.take();
    if let Some((id, _)) = open {
        control.close(id);
    }
    open_launcher(state, typed.to_string(), output, control);
}

pub(super) fn toggle_launcher(
    state: &Rc<RefCell<State>>,
    output: Option<String>,
    control: &mut Control,
) {
    let open = state.borrow_mut().launcher.take();
    if let Some((id, _)) = open {
        log::debug!("the launcher is closed: asked again");
        control.close(id);
        return;
    }
    open_launcher(state, String::new(), output, control);
}

pub(super) fn open_launcher(
    state: &Rc<RefCell<State>>,
    typed: String,
    output: Option<String>,
    control: &mut Control,
) {
    log::debug!("the launcher is opened");
    // On the display it was asked for on (the panel's whose button
    // was pressed, else the one with the keyboard): what is chosen in
    // it opens on that display too, wherever the pointer and the
    // focus are by the time its window comes.
    let shown_on: Option<String> = output;
    let place = Place {
        name: "gevrek-launcher".to_string(),
        edge: Edge::Centre,
        level: Level::Overlay,
        width: crate::launcher::SIZE.0,
        height: crate::launcher::SIZE.1,
        reserve: false,
        overhang: 0,
        keyboard: Keyboard::Exclusive,
        margin: 0,
        output: shown_on.clone(),
    };
    // (Looked for once, when the launcher is opened.)
    let gamescope = crate::launcher::gamescope_is_there();
    let shared = Rc::clone(state);
    let mut fonts = false;
    // The icons this surface has as pictures of its own, by name.
    let mut icons_seen: std::collections::HashMap<String, egui::TextureHandle> = Default::default();
    let id = control.open(place, move |ui, control| {
        let context = ui.ctx().clone();
        let mut state = shared.borrow_mut();
        let state = &mut *state;
        if !fonts {
            theme::install_fonts_for(&context, &state.settings, gevrek_ui::fonts::Area::Launcher);
            fonts = true;
        }
        let palette = state.settings.resolve(egui::Theme::Dark, state.accent);
        theme::apply(&context, &palette, &state.settings);
        let asked = {
            // Programs' icons in one colour, where it says.
            let tint = state
                .running
                .as_ref()
                .map(|(config, _)| &config.desktop.shell.icon_tint)
                .filter(|tint| tint.enabled && tint.launcher)
                .map(|tint| {
                    tint.colour.map_or(palette.text, |(red, green, blue)| {
                        egui::Color32::from_rgb(red, green, blue)
                    })
                });
            let Some((_, launcher)) = state.launcher.as_mut() else {
                return Flow::Close;
            };
            launcher.tint = tint;
            let grey = tint.is_some();
            let hint = if gamescope {
                "Apps, sums, the web   / for all that can be typed   Shift+Enter gamescope"
            } else {
                "Search apps, sums, the web    / for all that can be typed"
            };
            crate::coach::mark(
                ui.ctx(),
                (state.ringed == Some("gevrek-launcher")).then_some(state.accent),
            );
            let icons = &mut state.icons;
            crate::launcher::draw(ui, &palette, launcher, hint, &mut |context, entry| {
                // (Grey where they are drawn in one colour.)
                let key = if grey {
                    format!("{}#grey", entry.icon)
                } else {
                    entry.icon.clone()
                };
                if let Some(picture) = icons_seen.get(&key) {
                    return Some(picture.clone());
                }
                // Not there yet: the line shows a letter, and is
                // drawn again when the icon was found.
                crate::patience::waited(context, || icons.answer(&entry.icon, 64).map(|_| ()));
                let found = icons.get(&entry.icon, 64)?;
                let pixels = if grey {
                    crate::panel::greyed(&found.pixels)
                } else {
                    found.pixels.clone()
                };
                let image = egui::ColorImage::from_rgba_unmultiplied(
                    [found.width as usize, found.height as usize],
                    &pixels,
                );
                let picture =
                    context.load_texture(key.clone(), image, egui::TextureOptions::LINEAR);
                icons_seen.insert(key, picture.clone());
                Some(picture)
            })
        };
        let mut flow = if asked.close {
            Flow::Close
        } else {
            Flow::Continue
        };
        // A file dragged out of it: it stays until that is over.
        let own = state.launcher.as_ref().map(|(own, _)| *own);
        if let Some(own) = own {
            if let Some(file) = &asked.drag {
                let scale = context.pixels_per_point();
                control.start_drag(own, crate::launcher::drag_of(file, &palette, scale));
            }
            if crate::launcher::drag_ended(&control.drag_events(own)) == Some(true) {
                flow = Flow::Close;
            }
        }
        if asked.run.is_some() {
            let setting = state.launcher.as_ref().map(|(_, open)| open.setting());
            let setting = setting.unwrap_or_default();
            run_line(state, asked, setting, gamescope, shown_on.as_deref());
            flow = Flow::Close;
        }
        if flow == Flow::Close {
            state.launcher = None;
        }
        flow
    });
    let mut state = state.borrow_mut();
    let mut launcher = make_launcher(&mut state);
    launcher.typed = typed;
    state.launcher = Some((id, launcher));
}
