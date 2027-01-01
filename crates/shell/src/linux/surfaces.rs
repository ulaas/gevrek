//! The small surfaces: control centre, power, a name asked for, the list of keys.

use super::*;

/// An application asks (through the portal) for keys of its own.
/// Those it has already are answered at once; for new ones the user
/// is asked, and allowed they are added to the running
/// configuration as bindings.
pub(super) fn open_shortcuts(
    state: &Rc<RefCell<State>>,
    ask: crate::portal::ShortcutsAsk,
    control: &mut Control,
) {
    use crate::app_shortcuts::Plan;
    let planned = state.borrow().running.as_ref().map(|(config, _)| {
        crate::app_shortcuts::plan(&config.live_bindings(), &ask.app, &ask.wanted)
    });
    // (No configuration known, or a question is up already: refused.)
    let Some(planned) = planned.filter(|_| state.borrow().shortcut_ask.is_none()) else {
        log::debug!(
            "shortcuts for {} are refused: no configuration, or another question is up",
            ask.app
        );
        let _ = ask.answer.send_blocking(None);
        return;
    };
    if !planned
        .iter()
        .any(|(_, plan)| matches!(plan, Plan::Bind(_)))
    {
        let bound = state
            .borrow()
            .running
            .as_ref()
            .map(|(config, _)| crate::app_shortcuts::bound(&config.desktop.bindings, &ask.app));
        log::debug!("{} asks for no new shortcut: told what it has", ask.app);
        let _ = ask.answer.send_blocking(Some(bound.unwrap_or_default()));
        return;
    }
    log::debug!("the question of {}'s shortcuts is opened", ask.app);
    let place = Place {
        name: "gevrek-shortcuts".to_string(),
        edge: Edge::Centre,
        level: Level::Overlay,
        width: 520,
        height: (200 + 28 * planned.len().min(12)) as u32,
        reserve: false,
        overhang: 0,
        keyboard: Keyboard::Exclusive,
        margin: 0,
        output: None,
    };
    let drawn = Rc::clone(state);
    let mut fonts = false;
    let surface = control.open(place, move |ui, _| draw_shortcuts(&drawn, ui, &mut fonts));
    state.borrow_mut().shortcut_ask = Some((surface, ask, planned));
}

/// The question: Escape (or its button) refuses; only the button
/// that says so allows.
pub(super) fn draw_shortcuts(
    shared: &Rc<RefCell<State>>,
    ui: &mut egui::Ui,
    fonts: &mut bool,
) -> Flow {
    use crate::app_shortcuts::Plan;
    let context = ui.ctx().clone();
    let mut state = shared.borrow_mut();
    if !*fonts {
        theme::install_fonts_for(&context, &state.settings, gevrek_ui::fonts::Area::Dialogs);
        *fonts = true;
    }
    let palette = state.settings.resolve(egui::Theme::Dark, state.accent);
    theme::apply(&context, &palette, &state.settings);
    let Some((_, ask, planned)) = state.shortcut_ask.as_ref() else {
        return Flow::Close;
    };
    let mut said: Option<bool> = context
        .input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        .then_some(false);
    egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(palette.surface)
                    .stroke(egui::Stroke::new(1.0, palette.border_strong()))
                    .corner_radius(14)
                    .inner_margin(18),
            )
            .show(ui, |ui| {
                ui.label(
                    egui::RichText::new("Keys for an application")
                        .size(17.0)
                        .strong()
                        .color(palette.text),
                );
                ui.add_space(6.0);
                let who = if ask.app.is_empty() {
                    "An application"
                } else {
                    ask.app.as_str()
                };
                ui.label(
                    egui::RichText::new(format!(
                        "{who} asks for keys that work whatever window has the keyboard:"
                    ))
                    .color(palette.text),
                );
                ui.add_space(6.0);
                for (wanted, plan) in planned.iter().take(12) {
                    ui.horizontal(|ui| {
                        let what = if wanted.description.trim().is_empty() {
                            &wanted.id
                        } else {
                            &wanted.description
                        };
                        ui.label(egui::RichText::new(what).color(palette.text));
                        match plan {
                            Plan::Bind(chord) => {
                                ui.label(
                                    egui::RichText::new(chord.words())
                                        .monospace()
                                        .color(palette.accent_fg()),
                                );
                            }
                            Plan::Bound(keys) => {
                                ui.label(
                                    egui::RichText::new(format!("{keys} (it has them)"))
                                        .monospace()
                                        .color(palette.muted),
                                );
                            }
                            Plan::Not(why) => {
                                ui.label(
                                    egui::RichText::new(format!("no keys: {why}"))
                                        .color(palette.muted),
                                );
                            }
                        }
                    });
                }
                ui.add_space(6.0);
                ui.label(
                    egui::RichText::new(
                        "They are bindings like any other afterwards: changed or taken out in gevrek studio.",
                    )
                    .size(12.0)
                    .color(palette.faint),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::BOTTOM), |ui| {
                    if ui.button("Allow").clicked() {
                        said = Some(true);
                    }
                    if ui.button("Refuse").clicked() {
                        said = Some(false);
                    }
                });
            });
    let Some(said) = said else {
        return Flow::Continue;
    };
    let Some((_, ask, planned)) = state.shortcut_ask.take() else {
        return Flow::Close;
    };
    let Some((config, revision)) = state.running.clone().filter(|_| said) else {
        log::debug!("the shortcuts of {} are refused", ask.app);
        let _ = ask.answer.send_blocking(None);
        return Flow::Close;
    };
    let mut changed = config;
    for (wanted, plan) in &planned {
        if let Plan::Bind(chord) = plan {
            changed
                .desktop
                .bindings
                .extend(crate::app_shortcuts::bindings_of(&ask.app, wanted, chord));
        }
    }
    let bound = crate::app_shortcuts::bound(&changed.desktop.bindings, &ask.app);
    state.link.send(Request::Apply {
        config: Box::new(changed),
        base_revision: revision,
        client_id: "gevrek-shell".to_string(),
    });
    log::debug!("{} is given {} shortcuts", ask.app, bound.len());
    let _ = ask.answer.send_blocking(Some(bound));
    Flow::Close
}

/// A frosted surface is about to open: the display is taken as it is
/// now (beside what draws) for its glass to show, windows and all.
/// Until that has come the glass shows the wallpaper.
pub(super) fn glass_scene(state: &Rc<RefCell<State>>) {
    let mut state = state.borrow_mut();
    // (Another frosted surface is open: its picture serves, and has
    // not this one in it.)
    if !state.glass.enabled || state.centre.is_some() || state.control_centre.is_some() {
        return;
    }
    state.frost_scene = None;
    state.frost_asked += 1;
    let asked = state.frost_asked;
    let (output, ..) = focused_place(&state);
    let Some(sender) = state.verdicts.clone() else {
        return;
    };
    std::thread::spawn(move || {
        let picture = crate::screenshot::take(output.as_deref())
            .ok()
            .and_then(|taken| crate::frost::frosted_scene(taken.width, taken.height, taken.pixels));
        sender.send(Message::Scene(asked, picture));
    });
}

/// Open the notification centre (what arrived, to look at again), or
/// close it when it is open.
pub(super) fn toggle_centre(
    state: &Rc<RefCell<State>>,
    output: Option<String>,
    control: &mut Control,
) {
    // Open: it goes (the way it came), and is closed when it is gone.
    if let Some((id, coming)) = state.borrow_mut().centre.as_mut() {
        log::debug!("the notification centre goes: asked again");
        coming.leave(Instant::now());
        control.redraw(*id);
        return;
    }
    log::debug!("the notification centre is opened");
    glass_scene(state);
    let place = Place {
        name: "gevrek-notification-centre".to_string(),
        edge: Edge::Right,
        level: Level::Overlay,
        width: 400,
        height: 0,
        reserve: false,
        // (It does not take the keyboard from the window that has
        // it: it has the keyboard when something in it is pressed.)
        overhang: 0,
        keyboard: Keyboard::OnDemand,
        margin: 12,
        // (On the display it was asked for on: `crate::panel::On`.)
        output: output.clone(),
    };
    let shared = Rc::clone(state);
    let mut query = String::new();
    let mut fonts = false;
    let id = control.open(place, move |ui, _| {
        let context = ui.ctx().clone();
        let mut state = shared.borrow_mut();
        if !fonts {
            theme::install_fonts_for(
                &context,
                &state.settings,
                gevrek_ui::fonts::Area::Notifications,
            );
            fonts = true;
        }
        let palette = state.settings.resolve(egui::Theme::Dark, state.accent);
        theme::apply(&context, &palette, &state.settings);
        let escape =
            context.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        let now = Instant::now();
        let Some((_, coming)) = state.centre else {
            return Flow::Close;
        };
        if coming.gone(now, state.moving) {
            state.centre = None;
            return Flow::Close;
        }
        let glass = crate::frost::texture(
            &context,
            state.frost_scene.as_ref().or(state.frost.as_ref()),
        );
        let display = state
            .wm
            .as_ref()
            .and_then(crate::frost::display_with_keyboard)
            .unwrap_or(egui::Vec2::ZERO);
        let look = crate::frost::Look {
            glass: glass.as_ref().filter(|_| state.glass.enabled),
            tint: state.glass.tint,
            // (At the right edge, a margin in from it and from the top.)
            origin: egui::pos2(display.x - 12.0 - 400.0, 12.0),
            display,
            shown: coming.shown(now, state.moving),
            from_right: true,
        };
        crate::coach::mark(
            ui.ctx(),
            (state.ringed == Some("gevrek-notification-centre")).then_some(state.accent),
        );
        let asked = crate::notifications::draw_centre(
            ui,
            &palette,
            &state.notes,
            now,
            &mut query,
            &look,
            state.clipboard.is_some(),
        );
        if let Some(id) = asked.copy {
            copy_note(&state, id);
        }
        let close = escape || asked.close;
        state.notes.quiet = asked.quiet;
        if let Some(id) = asked.forget_one {
            state.notes.forget_one(id);

            context.request_repaint();
        }
        if asked.forget {
            state.notes.forget_history();
        }
        if close {
            if let Some((_, coming)) = state.centre.as_mut() {
                coming.leave(now);
            }
            context.request_repaint();
        }
        Flow::Continue
    });
    // (Beside the panels, not over them, where there is room.)
    control.keep_clear_of_panels(id);
    state.borrow_mut().centre = Some((id, crate::frost::Coming::new(Instant::now())));
}

/// Open the control centre, or close it when it is open.
pub(super) fn toggle_control(
    state: &Rc<RefCell<State>>,
    output: Option<String>,
    control: &mut Control,
) {
    // Open: it goes (the way it came), and is closed when it is gone.
    if let Some((id, _, _, coming)) = state.borrow_mut().control_centre.as_mut() {
        log::debug!("the control centre goes: asked again");
        coming.leave(Instant::now());
        control.redraw(*id);
        return;
    }
    log::debug!("the control centre is opened");
    glass_scene(state);
    let place = Place {
        name: "gevrek-control-centre".to_string(),
        edge: Edge::Right,
        level: Level::Overlay,
        width: crate::control::WIDTH,
        height: 0,
        reserve: false,
        // (It does not take the keyboard from the window that has
        // it: it has the keyboard when something in it is pressed.)
        overhang: 0,
        keyboard: Keyboard::OnDemand,
        margin: 12,
        // (On the display it was asked for on: `crate::panel::On`.)
        output: output.clone(),
    };
    let shared = Rc::clone(state);
    let mut fonts = false;
    let id = control.open(place, move |ui, control| {
        let context = ui.ctx().clone();
        let asked = {
            let mut state = shared.borrow_mut();
            let state = &mut *state;
            if !fonts {
                theme::install_fonts_for(
                    &context,
                    &state.settings,
                    gevrek_ui::fonts::Area::ControlCentre,
                );
                fonts = true;
            }
            let palette = state.settings.resolve(egui::Theme::Dark, state.accent);
            theme::apply(&context, &palette, &state.settings);
            let escape = context
                .input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
            let now = Instant::now();
            let moving = state.moving;
            let glass = crate::frost::texture(
                &context,
                state.frost_scene.as_ref().or(state.frost.as_ref()),
            );
            let display = state
                .wm
                .as_ref()
                .and_then(crate::frost::display_with_keyboard)
                .unwrap_or(egui::Vec2::ZERO);
            let Some((_, held, mixer, coming)) = state.control_centre.as_mut() else {
                return Flow::Close;
            };
            if coming.gone(now, moving) {
                state.control_centre = None;
                return Flow::Close;
            }
            let look = crate::frost::Look {
                glass: glass.as_ref().filter(|_| state.glass.enabled),
                tint: state.glass.tint,
                // (At the right edge, a margin in from it and from the top.)
                origin: egui::pos2(display.x - 12.0 - crate::control::WIDTH as f32, 12.0),
                display,
                shown: coming.shown(now, moving),
                from_right: true,
            };
            let facts = crate::control::Facts {
                volume: state.system.volume,
                outputs: mixer.outputs.clone(),
                inputs: mixer.inputs.clone(),
                streams: mixer.streams.clone(),
                brightness: state.system.brightness,
                quiet: state.notes.quiet,
                night_light: state.night_light,
                recording: state.recording.is_some(),
                profiles: state.power_profiles.clone(),
                network: state.system.network.clone(),
                playing: state.playing.clone(),
                bluetooth: state.bluetooth.clone(),
                wifi: state.wifi.clone(),
                joining: state.wifi_joining.clone(),
                wifi_looking: state.wifi_looking,
            };
            crate::coach::mark(
                ui.ctx(),
                (state.ringed == Some("gevrek-control-centre")).then_some(state.accent),
            );
            let mut asked = crate::control::draw(ui, &palette, &facts, held, &look);
            if escape {
                asked.push(crate::control::Ask::Close);
            }
            asked
        };
        let mut close = false;
        for ask in asked {
            use crate::control::Ask;
            use gevrek_system::sound::{self, Device};
            // What takes a moment is done beside the shell, which is
            // told how things stand afterwards.
            let beside = |work: Box<dyn FnOnce() + Send>| {
                if let Some(sender) = shared.borrow().verdicts.clone() {
                    std::thread::spawn(move || {
                        work();
                        sender.send(Message::System(crate::panel::SystemView::read()));
                    });
                }
            };
            match ask {
                Ask::Close => close = true,
                Ask::Volume(step) => beside(Box::new(move || {
                    sound::change(Device::Speaker, step);
                })),
                Ask::Mute => beside(Box::new(|| {
                    sound::toggle_mute(Device::Speaker);
                })),
                Ask::Output(_) | Ask::Input(_) | Ask::Stream(..) | Ask::StreamMute(_) => {
                    if let Some(sender) = shared.borrow().verdicts.clone() {
                        std::thread::spawn(move || {
                            match ask {
                                Ask::Output(device) => sound::choose_output(device),
                                Ask::Input(device) => sound::choose_input(device),
                                Ask::Stream(id, percent) => sound::set_stream(id, percent),
                                Ask::StreamMute(id) => sound::toggle_stream_mute(id),
                                _ => false,
                            };
                            sender.send(Message::Mixer(sound::mixer()));
                            sender.send(Message::System(crate::panel::SystemView::read()));
                        });
                    }
                }
                Ask::Brightness(step) => beside(Box::new(move || {
                    gevrek_system::brightness::change(step);
                })),
                Ask::Quiet(quiet) => shared.borrow_mut().notes.quiet = quiet,
                Ask::NightLight => {
                    let mut state = shared.borrow_mut();
                    // (Shown at once; the configuration says the same
                    // when it comes.)
                    state.night_light = !state.night_light;
                    let command = serde_json::json!({"command": "shell", "action": "night_light"});
                    state.link.send(Request::Dispatch(command.to_string()));
                    state.link.send(Request::Fetch);
                }
                Ask::Media(what) => {
                    let sender = shared.borrow().verdicts.clone();
                    std::thread::spawn(move || {
                        crate::media::tell(what);
                        // (The player has taken the key in a moment.)
                        std::thread::sleep(std::time::Duration::from_millis(400));
                        if let Some(sender) = sender {
                            sender.send(Message::Playing(crate::media::playing()));
                        }
                    });
                }
                Ask::Record => toggle_recording(&shared, false, control),
                Ask::Lock => {
                    let command = serde_json::json!({"command": "shell", "action": "lock"});
                    shared
                        .borrow()
                        .link
                        .send(Request::Dispatch(command.to_string()));
                    close = true;
                }
                Ask::PowerMenu => {
                    close = true;
                    // (On the display the control centre is on.)
                    toggle_power(&shared, output.clone(), control);
                }
                Ask::Settings(page) => {
                    close = true;
                    crate::control::open_studio(page);
                }
                Ask::Wifi(on) => {
                    if let Some(sender) = shared.borrow().verdicts.clone() {
                        std::thread::spawn(move || {
                            gevrek_system::wifi::set_enabled(on);
                            if on {
                                // (A radio that has just come on has
                                // heard nothing yet.)
                                look_for_networks(&sender);
                            } else {
                                sender.send(Message::Wifi(gevrek_system::wifi::read()));
                            }
                            sender.send(Message::System(crate::panel::SystemView::read()));
                        });
                    }
                }
                Ask::WifiJoin {
                    name,
                    known,
                    password,
                } => {
                    let sender = {
                        let mut state = shared.borrow_mut();
                        state.wifi_joining = Some(name.clone());
                        state.verdicts.clone()
                    };
                    if let Some(sender) = sender {
                        std::thread::spawn(move || {
                            if !gevrek_system::wifi::join(&name, known, password.as_deref()) {
                                log::warn!("the wireless network {name} was not joined");
                            }
                            sender.send(Message::Wifi(gevrek_system::wifi::read()));
                            sender.send(Message::System(crate::panel::SystemView::read()));
                        });
                    }
                    context.request_repaint();
                }
                Ask::Bluetooth(on) => {
                    if let Some(sender) = shared.borrow().verdicts.clone() {
                        std::thread::spawn(move || {
                            gevrek_system::bluetooth::set_power(on);
                            // (The radio takes a moment to follow:
                            // told as it stands until it has.)
                            for _ in 0..12 {
                                let now = gevrek_system::bluetooth::read();
                                let there = now.as_ref().is_none_or(|radio| radio.powered == on);
                                sender.send(Message::Bluetooth(now));
                                if there {
                                    break;
                                }
                                std::thread::sleep(std::time::Duration::from_millis(500));
                            }
                        });
                    }
                }
                Ask::BluetoothDevice(address, on) => {
                    if let Some(sender) = shared.borrow().verdicts.clone() {
                        std::thread::spawn(move || {
                            gevrek_system::bluetooth::connect(&address, on);
                            sender.send(Message::Bluetooth(gevrek_system::bluetooth::read()));
                        });
                    }
                }
                Ask::Profile(profile) => {
                    if let Some(sender) = shared.borrow().verdicts.clone() {
                        std::thread::spawn(move || {
                            gevrek_system::power_profile::choose(&profile);
                            sender.send(Message::Profiles(gevrek_system::power_profile::read()));
                        });
                    }
                }
            }
        }
        if close {
            // It goes; the surface is closed when it is gone.
            if let Some((_, _, _, coming)) = shared.borrow_mut().control_centre.as_mut() {
                coming.leave(Instant::now());
            }
            context.request_repaint();
        }
        Flow::Continue
    });
    // The devices to play on, as the sound server lists them now,
    // and the machine's power profiles. (The programs that play and
    // the devices to record from come a moment later: each program
    // is asked for its loudness.)
    let outputs = gevrek_system::sound::Mixer {
        outputs: gevrek_system::sound::outputs(),
        ..Default::default()
    };
    let profiles = gevrek_system::power_profile::read();
    // What is playing, and how bluetooth stands, are asked beside
    // the shell.
    if let Some(sender) = state.borrow().verdicts.clone() {
        std::thread::spawn(move || {
            sender.send(Message::Mixer(gevrek_system::sound::mixer()));
            sender.send(Message::Playing(crate::media::playing()));
            sender.send(Message::Bluetooth(gevrek_system::bluetooth::read()));
            // (Last: looking for networks may take a few seconds.)
            let wifi = gevrek_system::wifi::read();
            let none_heard = wifi
                .as_ref()
                .is_some_and(|wifi| wifi.enabled && wifi.networks.is_empty());
            sender.send(Message::Wifi(wifi));
            if none_heard {
                look_for_networks(&sender);
            }
        });
    }
    let mut state = state.borrow_mut();
    state.power_profiles = profiles;
    // (Beside the panels, not over them, where there is room.)
    control.keep_clear_of_panels(id);
    state.control_centre = Some((
        id,
        Default::default(),
        outputs,
        crate::frost::Coming::new(Instant::now()),
    ));
}

/// Ask the system to look for wireless networks and tell how the
/// wireless side stands until some are heard (a radio that has just
/// come on, or a list that was never asked for, has none at first),
/// for a dozen seconds at most.
pub(super) fn look_for_networks(sender: &gevrek_shellkit::host::Sender<Message>) {
    sender.send(Message::WifiLooking(true));
    gevrek_system::wifi::rescan();
    for round in 0..8 {
        let now = gevrek_system::wifi::read();
        let done = now
            .as_ref()
            .is_none_or(|wifi| !wifi.enabled || !wifi.networks.is_empty());
        sender.send(Message::Wifi(now));
        if done {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(1500));
        // (Asked again half way: the first asking may have come
        // before the radio was ready to look.)
        if round == 3 {
            gevrek_system::wifi::rescan();
        }
    }
    sender.send(Message::WifiLooking(false));
}

/// Open the power menu, or close it when it is open.
pub(super) fn toggle_power(
    state: &Rc<RefCell<State>>,
    output: Option<String>,
    control: &mut Control,
) {
    if let Some((id, ..)) = state.borrow_mut().power.take() {
        log::debug!("the power menu is closed: asked again");
        control.close(id);
        return;
    }
    log::debug!("the power menu is opened");
    let place = Place {
        name: "gevrek-power".to_string(),
        edge: Edge::Centre,
        level: Level::Overlay,
        width: crate::power::SIZE.0,
        height: crate::power::SIZE.1,
        reserve: false,
        overhang: 0,
        keyboard: Keyboard::Exclusive,
        margin: 0,
        // (On the display it was asked for on: `crate::panel::On`.)
        output: output.clone(),
    };
    let shared = Rc::clone(state);
    let mut fonts = false;
    let id = control.open(place, move |ui, _| {
        let context = ui.ctx().clone();
        let mut state = shared.borrow_mut();
        if !fonts {
            theme::install_fonts_for(
                &context,
                &state.settings,
                gevrek_ui::fonts::Area::ControlCentre,
            );
            fonts = true;
        }
        let palette = state.settings.resolve(egui::Theme::Dark, state.accent);
        theme::apply(&context, &palette, &state.settings);
        let Some((_, armed, problem)) = state.power.clone() else {
            return Flow::Close;
        };
        let mut close =
            context.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        crate::coach::mark(
            ui.ctx(),
            (state.ringed == Some("gevrek-power")).then_some(state.accent),
        );
        let chosen = crate::power::draw(ui, &palette, armed, &problem);
        if let Some(choice) = chosen {
            match crate::power::step(choice, armed) {
                crate::power::Step::CarryOut(choice) => {
                    let done = match choice.command() {
                        Some(command) => {
                            state.link.send(Request::Dispatch(command.to_string()));
                            Ok(())
                        }
                        None => crate::power::ask_machine(choice),
                    };
                    match done {
                        Ok(()) => close = true,
                        Err(why) => {
                            if let Some(power) = state.power.as_mut() {
                                power.1 = None;
                                power.2 = why;
                            }
                        }
                    }
                }
                crate::power::Step::Arm(choice) => {
                    if let Some(power) = state.power.as_mut() {
                        power.1 = Some(choice);
                        power.2.clear();
                    }
                }
            }
            context.request_repaint();
        }
        if close {
            state.power = None;
            return Flow::Close;
        }
        Flow::Continue
    });
    state.borrow_mut().power = Some((id, None, String::new()));
}

/// Give the window manager a configuration the shell changed (a
/// workspace's title, what the taskbar shows). It is the shell's own
/// from this moment, so that a second change made before the window
/// manager has answered builds on the first; the revision it answers
/// with is taken in `Event::Applied`, and a change it refuses is told
/// and the running configuration fetched again.
pub(super) fn apply_configuration(state: &mut State, changed: gevrek_model::config::Config) {
    let revision = state.running.as_ref().map_or(0, |(_, revision)| *revision);
    state.link.send(Request::Apply {
        config: Box::new(changed.clone()),
        base_revision: revision,
        client_id: "gevrek-shell".to_string(),
    });
    crate::launcher::remember_by(&changed.desktop.shell.launcher);
    state.running = Some((changed, revision));
}

/// Ask for a workspace's new name, in a small box on the display of
/// the panel whose tab was pressed. Enter gives the workspace of that
/// display the name as its title, and leaves the workspaces of that
/// name on the other displays as they are (`panel::renaming`): it is
/// written into the configuration, which the window manager takes in
/// at once and has again when it is started anew. A name that cannot
/// be is said in the box, which stays.
///
/// `display` is the output the box is put on; `place` the display as
/// the window manager and the configuration name it, `name` what the
/// workspace is known by there, `label` what it is shown by now.
pub(super) fn ask_workspace_name(
    state: &Rc<RefCell<State>>,
    control: &mut Control,
    display: &str,
    place: gevrek_model::settings::DisplayRef,
    name: &str,
    label: &str,
) {
    if let Some((id, ..)) = state.borrow_mut().rename.take() {
        control.close(id);
    }
    let surface = Place {
        name: "gevrek-rename".to_string(),
        edge: Edge::Centre,
        level: Level::Overlay,
        width: crate::panel::RENAME_SIZE.0,
        height: crate::panel::RENAME_SIZE.1,
        reserve: false,
        overhang: 0,
        keyboard: Keyboard::Exclusive,
        margin: 0,
        output: Some(display.to_string()),
    };
    let key = name.to_string();
    let shared = Rc::clone(state);
    let mut fonts = false;
    let id = control.open(surface, move |ui, _| {
        let context = ui.ctx().clone();
        let mut state = shared.borrow_mut();
        let state = &mut *state;
        if !fonts {
            theme::install_fonts_for(&context, &state.settings, gevrek_ui::fonts::Area::Panel);
            fonts = true;
        }
        let palette = state.settings.resolve(egui::Theme::Dark, state.accent);
        theme::apply(&context, &palette, &state.settings);
        let Some((_, old, mut name, mut problem)) = state.rename.clone() else {
            return Flow::Close;
        };
        let mut close =
            context.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        let before = name.clone();
        match crate::panel::rename_box(ui, &palette, &old, &mut name, &problem) {
            Some(true) => {
                let running = state.running.as_ref().map(|(config, _)| config);
                match crate::panel::renaming(running, &place, &key, &name) {
                    crate::panel::Renaming::Nothing => close = true,
                    crate::panel::Renaming::Refused(why) => problem = why,
                    crate::panel::Renaming::Apply(changed) => {
                        log::info!(
                            "workspace {key:?} of {} is shown as {:?} from now on",
                            place.name(),
                            name.trim()
                        );
                        apply_configuration(state, *changed);
                        state
                            .link
                            .send(Request::StateAfter(std::time::Duration::from_millis(120)));
                        close = true;
                    }
                }
            }
            Some(false) => close = true,
            None => {
                if name != before {
                    problem.clear();
                }
            }
        }
        if close {
            state.rename = None;
            return Flow::Close;
        }
        if let Some(rename) = state.rename.as_mut() {
            rename.2 = name;
            rename.3 = problem;
        }
        Flow::Continue
    });
    state.borrow_mut().rename = Some((id, label.to_string(), label.to_string(), String::new()));
}
