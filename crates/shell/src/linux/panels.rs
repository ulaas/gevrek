//! The panels, their menus and the tray.

use super::*;

/// Look at what the panels' later modules show (the machine's load,
/// what is playing, what a panel's own program writes) for as long as
/// a panel shows it, beside the shell; started anew when the panels
/// want something else of it, and not at all while they want nothing.
pub(super) fn watch_extras(state: &mut State) {
    let Some(wanted) = crate::panel::extras_to_watch(&state.bars, state.extras_watch.as_ref())
    else {
        return;
    };
    state
        .custom
        .retain(|panel, _| wanted.custom.iter().any(|(id, _)| id == panel));
    if !wanted.load {
        state.load = None;
    }
    if !wanted.remote {
        state.remote_windows = 0;
    }
    if !wanted.programs {
        state.beacon = Vec::new();
    }
    if !wanted.gpu {
        state.gpu = None;
    }
    if !wanted.media {
        state.panel_playing = None;
    }
    let Some(sender) = state.extras_sender.clone() else {
        return;
    };
    let mut said: Option<Option<(String, bool)>> = None;
    state.extras_watch = crate::extras::watch(wanted, move |news| {
        if news == crate::extras::News::MediaDue {
            // Asked here, beside the shell, and told when another.
            let now = crate::media::playing().map(|playing| (playing.line(), playing.playing));
            if said.as_ref() != Some(&now) {
                said = Some(now.clone());
                sender.send(Message::PanelPlaying(now));
            }
        } else {
            sender.send(Message::Extra(news));
        }
    });
}

/// The display of this name, as a configuration can name it: with
/// what the window manager tells of it (its connector, whether it is
/// the primary one) where that is known.
pub(super) fn display_of(state: &State, name: &str) -> gevrek_model::settings::DisplayRef {
    let known = state.wm.as_ref().and_then(|wm| {
        crate::panel::monitor_of(wm, name).map(|(index, monitor)| {
            gevrek_model::settings::DisplayRef::of_state(monitor, Some(index))
        })
    });
    let mut display = known.unwrap_or_default();
    if !display.is_called(name) {
        display.names.push(name.to_string());
    }
    display
}

/// The notch of the display of this name, as the window manager tells.
pub(super) fn notch_on(state: &State, name: &str) -> Option<crate::panel::Notch> {
    let (_, monitor) = crate::panel::monitor_of(state.wm.as_ref()?, name)?;
    crate::panel::notch_of(monitor)
}

/// The panel that stands beside that notch, if one is to.
pub(super) fn beside_notch<'a>(
    state: &'a State,
    name: &str,
) -> Option<&'a gevrek_model::settings::PanelProfile> {
    let display = display_of(state, name);
    gevrek_model::settings::PanelProfile::beside_notch(
        state.bars.iter().filter(|bar| bar.is_on(&display)),
    )
}

/// Bring the panels in line with the displays and the configuration:
/// each panel that is switched on, on each display it is on, at the
/// place the configuration gives it.
pub(super) fn sync_panels(state: &Rc<RefCell<State>>, control: &mut Control) {
    let mut shared = state.borrow_mut();
    let shared = &mut *shared;
    // What is wanted: the key of each panel on each display, and how
    // its surface is made.
    let mut wanted: Vec<(String, String, gevrek_model::settings::PanelProfile)> = Vec::new();
    // The displays whose rows beside the notch no panel is to stand in,
    // and how many those are: every surface stays below them.
    let mut strips: std::collections::HashMap<String, u32> = Default::default();
    if shared.with_panel {
        for output in &shared.outputs {
            let display = display_of(shared, output);
            let notch = notch_on(shared, output);
            let beside = beside_notch(shared, output).map(|bar| bar.id.clone());
            if let (Some(notch), None) = (notch, &beside) {
                strips.insert(output.clone(), notch.height);
            }
            for bar in shared.bars.iter().filter(|bar| bar.is_on(&display)) {
                wanted.push((
                    crate::panel::key(output, &bar.id),
                    output.clone(),
                    match notch {
                        Some(notch) if beside.as_ref() == Some(&bar.id) => {
                            bar.at_notch(notch.height)
                        }
                        _ => bar.clone(),
                    },
                ));
            }
        }
    }
    // (Which programs play, for the taskbars' buttons, while a panel has
    // a taskbar.)
    if let Some(sender) = shared.verdicts.clone() {
        let taskbar = wanted
            .iter()
            .any(|(_, _, bar)| bar.shows(gevrek_model::settings::PanelModule::Taskbar));
        crate::lively::watch_sounds(taskbar, move |sounds| {
            sender.send(Message::Sounding(sounds));
        });
    }
    // The strips beside the notches. (The compositor places what keeps
    // room in the order it came: where a strip comes or goes, the
    // panels of that display are made anew after it.)
    let names: std::collections::HashSet<String> = strips
        .keys()
        .chain(shared.notch_strips.keys())
        .cloned()
        .collect();
    let mut fresh_strips: Vec<(String, u32)> = Vec::new();
    for name in names {
        let height = strips.get(&name).copied();
        if shared.notch_strips.get(&name).map(|(made, _)| *made) == height {
            continue;
        }
        if let Some((_, id)) = shared.notch_strips.remove(&name) {
            control.close(id);
        }
        shared
            .panel_made
            .retain(|key, _| crate::panel::key_display(key) != name);
        fresh_strips.extend(height.map(|height| (name, height)));
    }
    // What is open and not wanted any more, or wanted at another
    // place (another edge, another height): its surface goes. (One
    // panel's, not all of them: the others stay as they are.)
    // (The shell's shadow: a panel that casts it has room for it.)
    let shadow = shared
        .running
        .as_ref()
        .map(|(config, _)| config.desktop.shell.shadow.clone());
    let gone: Vec<String> = shared
        .panels
        .keys()
        .filter(|key| {
            let made = shared.panel_made.get(*key);
            !wanted.iter().any(|(wanted, _, bar)| {
                wanted == *key && made == Some(&crate::panel::geometry(bar, shadow.as_ref()))
            })
        })
        .cloned()
        .collect();
    for key in gone {
        if let Some(id) = shared.panels.remove(&key) {
            log::debug!(
                "the panel {:?} of {} is closed: it is to be elsewhere, or not there",
                crate::panel::key_panel(&key),
                crate::panel::key_display(&key)
            );
            control.close(id);
        }
        shared.numbers.borrow_mut().forget(&key);
        if shared.panel_keys.as_deref() == Some(key.as_str()) {
            shared.panel_keys = None;
        }
        shared.panel_made.remove(&key);
    }
    for (name, height) in fresh_strips {
        let place = Place::reserved_strip("gevrek-notch", Edge::Top, height, Some(name.clone()));
        let id = control.open(place, |_, _| Flow::Continue);
        control.reach(id, Vec::new());
        log::debug!("no panel stands beside the notch of {name}: {height} rows are kept free");
        shared.notch_strips.insert(name, (height, id));
    }
    for (key, name, bar) in wanted {
        if shared.panels.contains_key(&key) {
            continue;
        }
        let (edge, height, margin, floating, overhang) =
            crate::panel::geometry(&bar, shadow.as_ref());
        let place = Place {
            name: "gevrek-panel".to_string(),
            edge: match edge {
                gevrek_model::settings::PanelEdge::Top => Edge::Top,
                gevrek_model::settings::PanelEdge::Bottom => Edge::Bottom,
                gevrek_model::settings::PanelEdge::Left => Edge::Left,
                gevrek_model::settings::PanelEdge::Right => Edge::Right,
            },
            level: Level::Above,
            // (Down a side, `height` is how wide the panel is, and
            // it is as high as the display.)
            width: if edge.is_upright() { height } else { 0 },
            height: if edge.is_upright() { 0 } else { height },
            // Windows keep clear of it, unless it floats over them.
            reserve: !floating,
            overhang,
            keyboard: Keyboard::Never,
            margin: margin as i32,
            output: Some(name.clone()),
        };
        log::debug!("the panel {:?} is opened on {name}", bar.id);
        let drawn = Rc::clone(state);
        let own = key.clone();
        let mut fonts = false;
        // What the wheel has turned over this panel and not yet
        // been counted for.
        let mut wheel = crate::panel::Wheel::default();
        // Its hint, and the parts of its surface the pointer reaches,
        // as they were told to the compositor the last time.
        let mut hints = crate::panel::Hints::default();
        let mut reach: Vec<egui::Rect> = Vec::new();
        // Whether it is out of sight, and what is soft behind it.
        let mut hiding = crate::panel::Hiding::default();
        let mut soft: Vec<gevrek_shellkit::look::BlurRegion> = Vec::new();
        // What other programs drag over it (to be pinned).
        let mut drops = crate::pins::Drops::default();
        let id = control.open(place, move |ui, control| {
            draw_panel(
                &drawn,
                &own,
                ui,
                &mut fonts,
                &mut wheel,
                &mut hints,
                &mut reach,
                (&mut hiding, &mut soft, &mut drops),
                control,
            )
        });
        control.accept_drops(id, Some(crate::pins::PANEL_DROPS));
        shared
            .panel_made
            .insert(key.clone(), crate::panel::geometry(&bar, shadow.as_ref()));
        shared.panels.insert(key, id);
    }
    // The displays' own corners, rounded as it says (none: as they are).
    let radius = shared.running.as_ref().map_or(0, |(config, _)| {
        crate::screen_corners::radius_of(&config.desktop.shell)
    });
    let outputs = if radius == 0 {
        Vec::new()
    } else {
        shared.outputs.clone()
    };
    shared.screen_corners.retain(|output, (made, surfaces)| {
        let same = *made == radius && outputs.contains(output);
        if !same {
            for surface in surfaces.iter() {
                control.close(*surface);
            }
        }
        same
    });
    for output in outputs {
        if shared.screen_corners.contains_key(&output) {
            continue;
        }
        let surfaces = crate::screen_corners::CORNERS
            .iter()
            .map(|corner| {
                let corner = *corner;
                let place = crate::screen_corners::place_of(corner, radius, Some(output.clone()));
                control.open(place, move |ui, _| {
                    crate::screen_corners::draw(ui, corner);
                    Flow::Continue
                })
            })
            .collect();
        log::debug!("the corners of {output} are rounded, {radius} points");
        shared.screen_corners.insert(output, (radius, surfaces));
    }
}

/// Bring the maps of the spaces in line with the window manager's state and
/// the configuration (`desktop.shell.space_map`).
pub(super) fn sync_minimaps(state: &Rc<RefCell<State>>, control: &mut Control) {
    let mut shared = state.borrow_mut();
    let shared = &mut *shared;
    let Some(profile) = shared
        .running
        .as_ref()
        .map(|(config, _)| config.desktop.shell.space_map.clone())
    else {
        return;
    };
    let mut wanted = std::collections::HashMap::new();
    if let Some(wm) = &shared.wm {
        for output in &shared.outputs {
            let seen = crate::panel::monitor_of(wm, output)
                .and_then(|(_, monitor)| crate::minimap::of(monitor, &profile));
            if let Some(seen) = seen {
                wanted.insert(output.clone(), seen);
            }
        }
    }
    shared.minimaps.retain(|output, (width, seen, surface)| {
        let stays = match wanted.get(output) {
            Some(now)
                if *width == profile.width
                    && now.corner == seen.corner
                    && control.is_open(*surface) =>
            {
                if now != seen {
                    *seen = now.clone();
                    control.redraw(*surface);
                }
                true
            }
            _ => false,
        };
        if stays {
            wanted.remove(output);
        } else {
            control.close(*surface);
        }
        stays
    });
    for (output, seen) in wanted {
        let place = crate::minimap::place_of(&profile, Some(output.clone()));
        let drawn = Rc::clone(state);
        let (own, mut fonts, mut reach) = (output.clone(), false, None);
        let surface = control.open(place, move |ui, control| {
            let context = ui.ctx().clone();
            let state = drawn.borrow();
            if !fonts {
                theme::install_fonts_for(&context, &state.settings, gevrek_ui::fonts::Area::Panel);
                fonts = true;
            }
            let palette = state.settings.resolve(egui::Theme::Dark, state.accent);
            theme::apply(&context, &palette, &state.settings);
            let Some((_, seen, surface)) = state.minimaps.get(&own) else {
                return Flow::Close;
            };
            let (card, pressed) = crate::minimap::draw(ui, &palette, seen);
            if reach != Some(card) {
                reach = Some(card);
                control.reach(*surface, vec![card]);
            }
            if let Some(window) = pressed {
                let go = crate::minimap::goes_to(window);
                state.link.send(Request::Dispatch(go));
            }
            Flow::Continue
        });
        log::debug!("the map of the space on {output} is shown");
        shared
            .minimaps
            .insert(output, (profile.width, seen, surface));
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_panel(
    shared: &Rc<RefCell<State>>,
    panel_key: &str,
    ui: &mut egui::Ui,
    fonts: &mut bool,
    wheel: &mut crate::panel::Wheel,
    hints: &mut crate::panel::Hints<SurfaceId>,
    reach: &mut Vec<egui::Rect>,
    (hiding, soft, drops): (
        &mut crate::panel::Hiding,
        &mut Vec<gevrek_shellkit::look::BlurRegion>,
        &mut crate::pins::Drops,
    ),
    control: &mut Control,
) -> Flow {
    // (The display's name, and this panel's id there.)
    let output = crate::panel::key_display(panel_key);
    let context = ui.ctx().clone();
    let state = shared.borrow();
    if !*fonts {
        theme::install_fonts_for(&context, &state.settings, gevrek_ui::fonts::Area::Panel);
        *fonts = true;
    }
    // (As the configuration has it now. Taken off this display
    // meanwhile: its surface is closed when the panels are brought
    // in line.)
    let Some(bar) = crate::panel::bar_on(
        &state.bars,
        crate::panel::key_panel(panel_key),
        output,
        &display_of(&state, output),
    )
    .cloned() else {
        return Flow::Continue;
    };
    // Beside the display's notch: as high as that, and nothing of it
    // under the camera.
    let notch = notch_on(&state, output)
        .filter(|_| beside_notch(&state, output).is_some_and(|beside| beside.id == bar.id));
    let camera = notch.map(|notch| {
        let display = display_of(&state, output);
        let on_it = state.bars.iter().filter(|bar| bar.is_on(&display));
        let begins = crate::panel::begins_at(on_it, &bar.id);
        (notch.from - begins, notch.to - begins)
    });
    let bar = match notch {
        Some(notch) => bar.at_notch(notch.height),
        None => bar,
    };
    let palette = state.settings.resolve(egui::Theme::Dark, state.accent);
    theme::apply(&context, &palette, &state.settings);
    // A panel that is out of sight at times: in sight while the
    // pointer is on it or a menu of a panel is open, and for a while
    // after; out of sight, nothing is drawn, and the pointer reaches
    // only a strip of its surface at the display's edge (what is
    // under the rest gets its clicks).
    {
        let menu_open = state
            .menu
            .as_ref()
            .is_some_and(|(_, _, alive)| alive.strong_count() > 0);
        let held = context.input(|input| input.pointer.has_pointer()) || menu_open;
        // Over everything, full-screen windows too, while a menu of a
        // panel or the control centre is open; back after.
        let raise = menu_open || state.control_centre.is_some();
        if raise != hiding.raised {
            if let Some(panel) = state.panels.get(panel_key) {
                hiding.raised = raise;
                control.set_level(*panel, if raise { Level::Overlay } else { Level::Above });
            }
        }
        hiding.speed = Some(state.settings.animation_speed);
        let (in_sight, again) = hiding.step(
            bar.hide,
            state.covered.contains(panel_key),
            held,
            state.settings.reduce_motion,
            std::time::Instant::now(),
        );
        if let Some(again) = again {
            context.request_repaint_after(again);
        }
        if !in_sight {
            let strip = vec![crate::panel::hidden_reach(context.content_rect(), bar.edge)];
            if *reach != strip {
                *reach = strip;
                if let Some(panel) = state.panels.get(panel_key) {
                    control.reach(*panel, reach.clone());
                    if !soft.is_empty() {
                        soft.clear();
                        control.set_blur_regions(*panel, &[]);
                    }
                }
                log::debug!("the panel {:?} of {output} goes out of sight", bar.id);
            }
            crate::panel::draw_nothing(ui);
            return Flow::Continue;
        }
    }
    let mut view = state
        .wm
        .as_ref()
        .and_then(|wm| crate::panel::view(wm, output))
        .unwrap_or_default();
    view.camera = camera;
    // The programs pinned to this panel, its windows' programs, and
    // the order the person put the taskbar's buttons in. (Pins
    // another wrote meanwhile: every panel is drawn again.)
    let pins_list = crate::panel::pins_list(&bar, output);
    let (pinned, order, fresh) = state.pins.borrow_mut().with_installed(|board, apps| {
        let fresh = board.fresh();
        board.mark(&mut view.tasks, apps);
        board.mark(&mut view.all_tasks, apps);
        view.tasks = crate::pins::in_order(
            std::mem::take(&mut view.tasks),
            board.order(),
            &state.task_order,
        );
        view.all_tasks = crate::pins::in_order(
            std::mem::take(&mut view.all_tasks),
            board.order(),
            &state.task_order,
        );
        // (A program started from its pin whose window came is no
        // longer shown starting.)
        let settled = board.settle(&view.all_tasks);
        if board.anything_starting() {
            context.request_repaint_after(std::time::Duration::from_secs(1));
        }
        (
            board.shown(&pins_list, apps),
            board.order().to_vec(),
            fresh || settled,
        )
    });
    if fresh {
        for id in state.panels.values() {
            control.redraw(*id);
        }
    }
    let pins_locked = state.pins.borrow().locked(&pins_list);
    let numbers = numbers_shown(&state);
    let keys = state.panel_keys.as_deref() == Some(panel_key);
    // What another program drags over the panel, or let go on it.
    let surface = state.panels.get(panel_key).copied();
    let dropped = surface.and_then(|surface| drops.take(control.drag_events(surface)));
    let drop_over = drops.over;
    let keyboard = state.wm.as_ref().and_then(crate::panel::keyboard_layout);
    let ringed = state.ringed == Some(crate::tutoring::PANEL)
        && ring_display(state.wm.as_ref(), &state.facts.display)
            .0
            .is_none_or(|on| on == output);
    crate::coach::mark(ui.ctx(), ringed.then_some(state.accent));
    let asked = crate::panel::draw(
        ui,
        &crate::panel::Shown {
            bar: &bar,
            shadow: state
                .running
                .as_ref()
                .map(|(config, _)| &config.desktop.shell.shadow),
            icon_tint: state
                .running
                .as_ref()
                .map(|(config, _)| &config.desktop.shell.icon_tint)
                .filter(|tint| tint.enabled),
            view: &view,
            accent: state.accent,
            quiet: state.notes.quiet,
            notices: state.notices.len(),
            mode: &state.mode,
            recording: state.recording.is_some(),
            privacy: state
                .running
                .as_ref()
                .map(|(config, _)| &config.desktop.shell.privacy)
                .filter(|mark| mark.enabled),
            sharing: !state.casts.is_empty(),
            output: panel_key,
            tray: &state.tray_items,
            system: &state.system,
            keyboard: keyboard.as_ref(),
            extras: &crate::panel::Extras {
                remote: state.remote_windows,
                programs: crate::programs::all(state.wm.as_ref(), &state.beacon),
                ..crate::panel::extras_of(
                    state.load,
                    state.gpu,
                    state.panel_playing.clone(),
                    &state.custom,
                    &bar.id,
                )
            },
            slide: hiding.slide(std::time::Instant::now()),
            editing: state.arranging.as_deref() == Some(bar.id.as_str()),
            pins: &pinned,
            order: &order,
            pins_locked,
            drop_over,
            numbers,
            keys,
            lively: &state.lively,
        },
        Some(wheel),
    );
    state
        .numbers
        .borrow_mut()
        .drew(panel_key, &pins_list, view.focused, asked.numbered.clone());
    // A module was taken and put down elsewhere on the panel, or onto
    // another (it joins that one's group): kept in the configuration.
    let placed = asked
        .module_moved
        .map(|moved| (moved, false))
        .or(asked.module_grouped.map(|grouped| (grouped, true)));
    if let (Some(((from, to), onto)), Some((config, revision))) = (placed, state.running.clone()) {
        let mut changed = config;
        let moved = changed
            .desktop
            .shell
            .panel_of_mut(&bar.id)
            .is_some_and(|own| {
                if onto {
                    own.group_onto(from, to)
                } else {
                    own.move_module(from, to)
                }
            });
        if moved {
            state.link.send(Request::Apply {
                config: Box::new(changed),
                base_revision: revision,
                client_id: "gevrek-shell".to_string(),
            });
        }
    }
    // What is playing was pressed; the panel's own words were; the
    // middle button on a window's button closes the window.
    crate::panel::carry_out(&asked, &bar, |command| {
        state.link.send(Request::Dispatch(command));
    });
    // The parts of the surface that are the panel: the pointer
    // reaches those, and what is under the rest gets its clicks.
    if !asked.reach.is_empty() && asked.reach != *reach {
        *reach = asked.reach.clone();
        if let Some(panel) = state.panels.get(panel_key) {
            control.reach(*panel, reach.clone());
        }
    }
    // What is behind the panel is shown soft, where it is to be and
    // the compositor can do it (told when it is other parts).
    if let Some(panel) = state.panels.get(panel_key) {
        let wanted = crate::panel::soft_parts(&bar, &asked.reach, control.blur_available());
        if wanted != *soft {
            control.set_blur_regions(*panel, &wanted);
            *soft = wanted;
        }
    }
    // The word about what the pointer rests on, on a surface of its
    // own: under the panel, or over it when the panel is at the
    // bottom (the compositor finds the side that has room).
    {
        use crate::panel::HintStep;
        // (While a menu of the panel is open nothing is said about
        // what the pointer rests on: the word would lie over the menu.)
        let menu_open = state
            .menu
            .as_ref()
            .is_some_and(|(_, _, alive)| alive.strong_count() > 0);
        // (Nor in the pass a menu is asked for, by the other button
        // on a window's button or a press on anything else: the menu
        // opens below, and the panel may not be drawn again before
        // the pointer moves. The picture of the window stayed up
        // over the menu until then.)
        let menu_asked = asked.task_actions.is_some()
            || asked.task_menu.is_some()
            || asked.layout_menu.is_some()
            || asked.notices.is_some()
            || asked.sound_menu.is_some()
            || asked.panel_menu.is_some()
            || asked.calendar.is_some()
            || asked.privacy_menu.is_some()
            || asked.remote_menu.is_some();
        let wanted = asked
            .hint
            .as_ref()
            .filter(|_| !menu_open && !menu_asked)
            .map(|(_, words)| words.as_str());
        match hints.step(wanted, std::time::Instant::now()) {
            HintStep::Nothing => {}
            HintStep::Close(surface) => control.close(surface),
            HintStep::Wait(long) => context.request_repaint_after(long),
            HintStep::Open(before) => {
                if let Some(surface) = before {
                    control.close(surface);
                }
                if let (Some((anchor, words)), Some(panel)) =
                    (asked.hint.clone(), state.panels.get(panel_key))
                {
                    // The hint of a window's button has the window's
                    // picture over its title: taken now, beside the
                    // shell (the compositor is asked for the pictures
                    // of the windows, and the one with this title is
                    // its), and shown when it is there.
                    let of_window = asked
                        .over_task
                        .filter(|(button, _)| *button == anchor)
                        .map(|(_, window)| window);
                    if let (Some(window), Some(sender)) = (of_window, state.verdicts.clone()) {
                        let title = view
                            .tasks
                            .iter()
                            .find(|task| task.id == window)
                            .map(|task| task.title.clone())
                            .unwrap_or_default();
                        let _ = std::thread::Builder::new()
                            .name("gevrek-thumbs".to_string())
                            .spawn(move || {
                                let found = crate::thumbs::take_all(420)
                                    .into_iter()
                                    .find(|thumb| thumb.title == title && thumb.width > 0);
                                if let Some(picture) = found {
                                    sender.send(Message::Preview(window, picture));
                                }
                            });
                    }
                    let size = match of_window {
                        Some(_) => crate::panel::task_hint_size(ui, &words),
                        None => crate::panel::hint_size(ui, &words),
                    };
                    let pictured = Rc::clone(shared);
                    let mut shown_picture: Option<(u64, egui::TextureHandle)> = None;
                    let look = bar.clone();
                    let said = words.clone();
                    let mut fonts = false;
                    let settings = state.settings.clone();
                    let beside = bar.edge.is_upright();
                    let surface = control.hint(*panel, anchor, size, beside, move |ui, _| {
                        if !fonts {
                            theme::install_fonts_for(
                                ui.ctx(),
                                &settings,
                                gevrek_ui::fonts::Area::Panel,
                            );
                            fonts = true;
                        }
                        let Some(window) = of_window else {
                            crate::panel::draw_hint(ui, &look, &said);
                            return Flow::Continue;
                        };
                        if let Ok(state) = pictured.try_borrow() {
                            if let Some((stamp, picture)) = state.previews.get(&window) {
                                if shown_picture.as_ref().map(|(known, _)| *known) != Some(*stamp) {
                                    let image = egui::ColorImage::from_rgba_unmultiplied(
                                        [picture.width as usize, picture.height as usize],
                                        &picture.rgba,
                                    );
                                    shown_picture = Some((
                                        *stamp,
                                        ui.ctx().load_texture(
                                            format!("task-{window}"),
                                            image,
                                            egui::TextureOptions::LINEAR,
                                        ),
                                    ));
                                }
                            }
                        }
                        crate::panel::draw_task_hint(
                            ui,
                            &look,
                            &said,
                            shown_picture.as_ref().map(|(_, picture)| picture),
                        );
                        Flow::Continue
                    });
                    state.task_hint.set(of_window.map(|_| surface));
                    hints.shown = Some((surface, words));
                }
            }
        }
    }
    // Louder, quieter or muted: done off this thread, and what the
    // sound is afterwards comes back as the others' news does.
    if let (Some(ask), Some(sender)) = (asked.sound, state.verdicts.clone()) {
        std::thread::spawn(move || {
            use gevrek_system::sound::{self, Device};
            match ask {
                crate::panel::SoundAsk::Step(by) => sound::change(Device::Speaker, by),
                crate::panel::SoundAsk::Mute => sound::toggle_mute(Device::Speaker),
            };
            sender.send(Message::System(crate::panel::SystemView::read()));
        });
    }
    // The wheel over the brightness.
    if let (Some(by), Some(sender)) = (asked.brightness, state.verdicts.clone()) {
        std::thread::spawn(move || {
            gevrek_system::brightness::change(by);
            sender.send(Message::System(crate::panel::SystemView::read()));
        });
    }
    // The recording's mark: the recording ends (as its key ends it).
    let end_recording = asked.end_recording;
    let end_sharing = asked.end_sharing;
    let share_other = asked.share_other;
    // What presses and the wheel were set to do (`presses`).
    // (What of it is the shell's comes back to it, and opens on this
    // panel's display.)
    for command in &asked.run {
        asking_from(&state, output, command);
        state.link.send(Request::Dispatch(command.clone()));
    }
    // The keyboard's layout: on to the next one, or back.
    if let Some(next) = asked.keyboard {
        state
            .link
            .send(Request::Dispatch(crate::panel::switch_keyboard_layout(
                next,
            )));
    }
    // A button of the taskbar: to that window.
    if let Some(id) = asked.go {
        state.link.send(Request::Dispatch(
                serde_json::json!({"command": "focus_window", "selector": {"kind": "handle", "value": id}})
                    .to_string(),
            ));
    }
    // The taskbar's own button: whose windows it has. Kept in the
    // configuration, so it is the same after gevrek is started again.
    if let Some(all) = asked.all_tasks {
        if let Some((config, revision)) = state.running.clone() {
            let mut changed = config;
            if let Some(own) = changed.desktop.shell.panel_of_mut(&bar.id) {
                own.tasks_of_all_workspaces = all;
            }
            state.link.send(Request::Apply {
                config: Box::new(changed),
                base_revision: revision,
                client_id: "gevrek-shell".to_string(),
            });
        }
    }
    // By the display and the workspace's name there, not by its place
    // among the tabs: a place that is stale by the time the window
    // manager hears of it would name another workspace, or make one.
    let show = asked
        .show
        .and_then(|index| crate::panel::show_tab(&view, index));
    // A right-click on a workspace's tab: its new name is asked for.
    let rename = asked
        .rename
        .and_then(|index| view.tabs.get(index))
        .map(|tab| (view.place.clone(), tab.name.clone(), tab.label.clone()));
    let wanted = asked
        .layout_menu
        .map(|anchor| (Menu::Layouts, anchor))
        .or(asked.notices.map(|anchor| (Menu::Notices, anchor)))
        .or(asked.sound_menu.map(|anchor| (Menu::Sound, anchor)))
        .or(asked.task_menu.as_ref().map(|(anchor, windows)| {
            (
                Menu::Windows(windows.first().copied().unwrap_or(0)),
                *anchor,
            )
        }))
        .or(asked
            .task_actions
            .as_ref()
            .map(|(anchor, target)| (Menu::TaskActions(target.menu_key()), *anchor)))
        .or(asked.panel_menu.map(|anchor| (Menu::Panel, anchor)))
        .or(asked.calendar.map(|anchor| (Menu::Calendar, anchor)))
        .or(asked.privacy_menu.map(|anchor| (Menu::Privacy, anchor)))
        .or(asked
            .remote_menu
            .map(|anchor| (Menu::RemoteWindows, anchor)))
        .or(asked.programs_menu.map(|anchor| (Menu::Programs, anchor)));
    // (The windows a button of the taskbar lists, as they are now.)
    let listed = asked
        .task_menu
        .as_ref()
        .map(|(_, windows)| crate::panel::tasks_of_ids(&view, windows))
        .unwrap_or_default();
    // (What the other button was pressed on, as it is now, and what
    // each line of its menu sends.)
    let acted = asked.task_actions.as_ref().and_then(|(_, target)| {
        let playing = crate::media::playing()
            .map(|playing| (playing.player.clone(), playing.line(), playing.playing));
        let mut jump = state.pins.borrow_mut().with_installed(|_, apps| {
            crate::panel::jump_of(&view, target, asked.task_extra.as_ref(), apps, playing)
        });
        jump.own_list = state.pins.borrow().pins().is_own(&pins_list);
        crate::panel::task_lines(&view, target, &pinned, &pins_list, pins_locked, &jump)
    });
    let pressed = asked.pressed;
    let tray = asked.tray;
    // The wheel and the middle button on an icon of the tray.
    if let Some(host) = &state.tray {
        if let Some((key, notches)) = asked.tray_wheel.clone() {
            host.ask(crate::tray::Ask::Scroll {
                key,
                notches,
                sideways: false,
            });
        }
        if let Some(key) = asked.tray_middle.clone() {
            host.ask(crate::tray::Ask::Middle { key });
        }
    }
    let notices = Rc::clone(&state.notices);
    if let Some(command) = &show {
        state.link.send(Request::Dispatch(command.clone()));
    }
    let panel = state.panels.get(panel_key).copied();
    let open = state
        .menu
        .as_ref()
        .filter(|(_, _, alive)| alive.strong_count() > 0)
        .map(|(id, which, _)| (*id, *which));
    drop(state);
    // A button of the taskbar was put down on another's place: the
    // order is the person's from here on, on every panel (the pins'
    // in their file, the programs' kept too).
    if let Some((moved, onto)) = &asked.slot_moved {
        let mut state = shared.borrow_mut();
        let state = &mut *state;
        let mixed = bar.running == gevrek_model::settings::RunningPlace::Mixed;
        let moved = state.pins.get_mut().moved(
            &pins_list,
            mixed,
            &asked.slots,
            moved,
            onto,
            &mut state.task_order,
        );
        if moved {
            for id in state.panels.values() {
                control.redraw(*id);
            }
        }
    }
    // What another program dragged over the panel: whether it can be
    // dropped here, or, let go, pinned where the place opened.
    if let (Some(surface), Some(_)) = (surface, drop_over) {
        control.answer_drag(surface, drops.answer(asked.pin_drop.is_some()));
    }
    if let Some((_, said)) = dropped {
        drops.over = None;
        if let Some(place) = &asked.pin_drop {
            let pinned = shared
                .borrow()
                .pins
                .borrow_mut()
                .with_installed(|board, apps| {
                    board.dropped(&pins_list, place.before.as_deref(), &said, apps)
                });
            log::info!("pins: {said:?} dropped on the panel of {output}: pinned {pinned}");
        }
        for id in shared.borrow().panels.values() {
            control.redraw(*id);
        }
    }
    // A window's button was put down among the pins: its program is
    // pinned there. A pin let go off the panel is taken off.
    if let Some((window, place)) = &asked.window_pinned {
        let at = shared
            .borrow()
            .pins
            .borrow()
            .place_before(&pins_list, place.before.as_deref());
        let action = gevrek_model::command::PinsAction::PinWindow {
            window: *window,
            list: Some(pins_list.clone()),
            at,
        };
        act_on_pins(shared, &action, control);
    }
    // The taskbar gives the keyboard back.
    if asked.leave_keys && keys {
        leave_taskbar_keys(shared, control);
    }
    if let Some(pin) = &asked.unpin {
        let action = gevrek_model::command::PinsAction::Unpin {
            pin: pin.clone(),
            list: Some(pins_list.clone()),
        };
        act_on_pins(shared, &action, control);
    }
    // A pinned program was pressed: started, its window on this
    // panel's display.
    if let Some(key) = &asked.open_pin {
        let start = shared
            .borrow()
            .pins
            .borrow_mut()
            .with_installed(|board, apps| board.start_of(&pins_list, key, apps));
        for id in shared.borrow().panels.values() {
            control.redraw(*id);
        }
        match start {
            Some(start) => start_pinned(&shared.borrow(), start, Some(output)),
            None => log::info!("pins: {key:?} starts nothing"),
        }
    }
    if end_recording {
        toggle_recording(shared, false, control);
    }
    if end_sharing {
        end_sharing_all(shared);
    }
    if share_other {
        open_share_other(shared, control);
    }
    if let Some((place, name, label)) = rename {
        ask_workspace_name(shared, control, output, place, &name, &label);
    }
    match pressed {
        // (On this panel's display, whichever has the keyboard.)
        Some(PanelModule::Launcher) => toggle_launcher(shared, Some(output.to_string()), control),
        Some(PanelModule::Notifications) => {
            toggle_centre(shared, Some(output.to_string()), control)
        }
        Some(PanelModule::Power) => toggle_power(shared, Some(output.to_string()), control),
        Some(PanelModule::Network | PanelModule::ControlCentre) => {
            toggle_control(shared, Some(output.to_string()), control)
        }
        _ => {}
    }
    // Another workspace is asked for: the menu was for this one.
    if let (Some((id, _)), true, None) = (open, show.is_some(), wanted) {
        control.close(id);
        shared.borrow_mut().menu = None;
    }
    if let Some((key, menu, anchor)) = tray {
        // The tray's own button: the list of every icon, under it; a
        // second press puts the list away.
        if key == crate::tray_choice::TRAY_MORE {
            if let Some((id, was)) = open {
                control.close(id);
                shared.borrow_mut().menu = None;
                if was == Menu::TrayList {
                    return Flow::Continue;
                }
            }
            if let Some(panel) = panel {
                open_tray_list(shared, panel, panel_key, anchor, control);
            }
            return Flow::Continue;
        }
        // A menu that is open goes, whichever it is; a second press
        // on an icon puts its menu away.
        if let Some((id, was)) = open {
            control.close(id);
            shared.borrow_mut().menu = None;
            if menu && was == Menu::Tray {
                return Flow::Continue;
            }
        }
        let mut state = shared.borrow_mut();
        let ask = if menu {
            // The menu is asked of the program; it opens when the
            // answer is there (`from_tray`).
            state.tray_wait = Some((panel_key.to_string(), key.clone(), anchor));
            crate::tray::Ask::Menu { key }
        } else {
            crate::tray::Ask::Activate { key }
        };
        if let Some(tray) = &state.tray {
            tray.ask(ask);
        }
        return Flow::Continue;
    }
    let (Some((which, anchor)), Some(panel)) = (wanted, panel) else {
        return Flow::Continue;
    };
    if let Some((id, was)) = open {
        control.close(id);
        shared.borrow_mut().menu = None;
        // A second press on the button puts its menu away.
        if was == which {
            return Flow::Continue;
        }
    }
    let alive = Rc::new(());
    // The menus that are the same on every system (`panel_menus`).
    let kind = match which {
        Menu::Layouts => crate::panel_menus::Menu::Layouts {
            current: view.layout.clone(),
            // Where the display shows another workspace than the one
            // with the keyboard, the choice is for the one shown here.
            // That one gets the keyboard first, asked for by the
            // display and its place there (see the tabs above).
            first: (!view.focused)
                .then(|| view.tabs.iter().position(|tab| tab.shown))
                .flatten()
                .and_then(|index| crate::panel::show_tab(&view, index)),
        },
        Menu::Notices => crate::panel_menus::Menu::Notices(notices),
        Menu::Sound => crate::panel_menus::Menu::Sound,
        Menu::Panel => crate::panel_menus::Menu::Panel(Box::new(bar.clone())),
        Menu::Calendar => crate::panel_menus::Menu::Calendar,
        Menu::RemoteWindows => crate::panel_menus::Menu::RemoteWindows,
        Menu::Programs => {
            let state = shared.borrow();
            crate::panel_menus::Menu::Programs(crate::programs::all(
                state.wm.as_ref(),
                &state.beacon,
            ))
        }
        Menu::Privacy => {
            let state = shared.borrow();
            crate::panel_menus::Menu::Privacy(crate::panel::in_use_shown(
                &state.system.privacy,
                !state.casts.is_empty(),
            ))
        }
        Menu::Windows(_) => {
            if listed.is_empty() {
                return Flow::Continue;
            }
            crate::panel_menus::Menu::Windows(
                listed,
                bar.task_press == gevrek_model::settings::TaskPress::Pictures,
            )
        }
        Menu::TaskActions(_) => {
            let Some(lines) = acted else {
                return Flow::Continue;
            };
            crate::panel_menus::Menu::TaskActions(lines)
        }
        // Opened when its program has answered, not from here.
        Menu::Tray | Menu::TrayList => return Flow::Continue,
    };
    let Some(menu) =
        crate::panel_menus::open(shared, panel, anchor, kind, Rc::clone(&alive), control)
    else {
        return Flow::Continue;
    };
    {
        let mut state = shared.borrow_mut();
        state.menu = Some((menu, which, Rc::downgrade(&alive)));
        state.menu_from = Some(output.to_string());
    }
    Flow::Continue
}

/// What the panel shows of the tray (see `tray_choice::for_panel`).
pub(super) fn tray_for_panel(state: &mut State) {
    // (The colour of the panel's words, as light as they are.)
    let palette = state.settings.resolve(egui::Theme::Dark, state.accent);
    let colour = (palette.text.r(), palette.text.g(), palette.text.b());
    state.tray_items = Rc::new(crate::tray_choice::for_panel(
        &state.tray_all,
        &state.tray_on_panel,
        colour,
    ));
}

/// The list of every icon of the tray, under the tray's own button:
/// a switch for whether an icon stands on the panel, and a press on
/// an icon's line is a press on the icon.
pub(super) fn open_tray_list(
    shared: &Rc<RefCell<State>>,
    panel: SurfaceId,
    output: &str,
    anchor: egui::Rect,
    control: &mut Control,
) {
    use crate::tray_choice::TrayAsk;
    let size = crate::tray_choice::tray_list_size(shared.borrow().tray_all.len());
    let alive = Rc::new(());
    let held = Rc::clone(&alive);
    let state = Rc::clone(shared);
    let output = output.to_string();
    let mut fonts = false;
    let mut pictures = std::collections::HashMap::new();
    let menu = control.popup(panel, anchor, size, move |ui, control| {
        let _held = &held;
        let context = ui.ctx().clone();
        let mut shared = state.borrow_mut();
        let shared = &mut *shared;
        if !fonts {
            theme::install_fonts_for(&context, &shared.settings, gevrek_ui::fonts::Area::Panel);
            fonts = true;
        }
        let palette = shared.settings.resolve(egui::Theme::Dark, shared.accent);
        theme::apply(&context, &palette, &shared.settings);
        // (Escape puts a menu away, as a press elsewhere does.)
        if crate::panel::menu_escape(&context) {
            return Flow::Close;
        }
        match crate::tray_choice::tray_list_draw(
            ui,
            &palette,
            &shared.tray_all,
            &shared.tray_on_panel,
            &mut pictures,
        ) {
            TrayAsk::Nothing => Flow::Continue,
            TrayAsk::Stand(name, on) => {
                if on {
                    shared.tray_on_panel.insert(name);
                } else {
                    shared.tray_on_panel.remove(&name);
                }
                crate::tray_choice::keep_tray_choice(&shared.tray_on_panel);
                tray_for_panel(shared);
                for id in shared.panels.values() {
                    control.redraw(*id);
                }
                context.request_repaint();
                Flow::Continue
            }
            TrayAsk::Press(key, menu) => {
                let ask = if menu {
                    // Its menu opens where the list was.
                    shared.tray_wait = Some((output.clone(), key.clone(), anchor));
                    crate::tray::Ask::Menu { key }
                } else {
                    crate::tray::Ask::Activate { key }
                };
                if let Some(tray) = &shared.tray {
                    tray.ask(ask);
                }
                shared.menu = None;
                Flow::Close
            }
        }
    });
    shared.borrow_mut().menu = Some((menu, Menu::TrayList, Rc::downgrade(&alive)));
}

/// The tray's icons changed, or the menu that was asked for is there:
/// it opens under its icon, and a press on a line is sent to the
/// icon's program.
pub(super) fn from_tray(
    shared: &Rc<RefCell<State>>,
    message: crate::tray::FromTray,
    control: &mut Control,
) {
    let (key, menu) = match message {
        crate::tray::FromTray::Items(items) => {
            let mut state = shared.borrow_mut();
            // A menu is not waited for from a program that is gone.
            let waited = state.tray_wait.take();
            state.tray_wait =
                waited.filter(|(_, key, _)| items.iter().any(|item| item.key == *key));
            // Every icon is kept; on the panel stand those the person
            // put there, and the tray's own button for the list.
            state.tray_all = items
                .into_iter()
                .map(|item| {
                    let name = item.name.clone();
                    (item, name)
                })
                .collect();
            tray_for_panel(&mut state);
            for id in state.panels.values() {
                control.redraw(*id);
            }
            // (The list of the icons, where it is open, shows them.)
            if let Some((id, Menu::TrayList, _)) = &state.menu {
                control.redraw(*id);
            }
            return;
        }
        crate::tray::FromTray::Menu { key, menu } => (key, menu),
    };
    // The menu that is open, read again (a submenu was opened and
    // its program may have filled it): shown as it is now.
    {
        let state = shared.borrow();
        if let (Some((id, Menu::Tray, _)), Some((open, kept))) = (&state.menu, &state.tray_menu) {
            if *open == key && state.tray_wait.is_none() {
                *kept.borrow_mut() = menu;
                control.redraw(*id);
                return;
            }
        }
    }
    let waited = {
        let mut state = shared.borrow_mut();
        match state.tray_wait.take() {
            Some(waited) if waited.1 == key => waited,
            // Another one was asked for since.
            other => {
                state.tray_wait = other;
                return;
            }
        }
    };
    let (output, _, anchor) = waited;
    let Some(panel) = shared.borrow().panels.get(&output).copied() else {
        return;
    };
    if crate::tray::lines(&menu).is_empty() {
        return;
    }
    // Another menu that was opened meanwhile gives way.
    if let Some((id, _, _)) = shared.borrow_mut().menu.take() {
        control.close(id);
    }
    let size = crate::panel::tray_menu_size(&menu);
    let menu = Rc::new(RefCell::new(menu));
    let kept = Rc::clone(&menu);
    let mut path: Vec<i32> = Vec::new();
    let opened = key.clone();
    let alive = Rc::new(());
    let held = Rc::clone(&alive);
    let state = Rc::clone(shared);
    let mut fonts = false;
    let surface = control.popup(panel, anchor, size, move |ui, _| {
        let _held = &held;
        let context = ui.ctx().clone();
        let shared = state.borrow();
        if !fonts {
            theme::install_fonts_for(&context, &shared.settings, gevrek_ui::fonts::Area::Panel);
            fonts = true;
        }
        let palette = shared.settings.resolve(egui::Theme::Dark, shared.accent);
        theme::apply(&context, &palette, &shared.settings);
        // (Escape puts a menu away, as a press elsewhere does.)
        if crate::panel::menu_escape(&context) {
            return Flow::Close;
        }
        match crate::panel::tray_menu(ui, &palette, &menu.borrow(), &mut path) {
            None => Flow::Continue,
            // A submenu: its program is told, and the menu stays.
            Some(crate::panel::TrayMenuAsk::Open(id)) => {
                if let Some(tray) = &shared.tray {
                    tray.ask(crate::tray::Ask::Open {
                        key: key.clone(),
                        id,
                    });
                }
                Flow::Continue
            }
            Some(crate::panel::TrayMenuAsk::Press(id)) => {
                if let Some(tray) = &shared.tray {
                    tray.ask(crate::tray::Ask::Press {
                        key: key.clone(),
                        id,
                    });
                }
                Flow::Close
            }
        }
    });
    let mut state = shared.borrow_mut();
    state.menu = Some((surface, Menu::Tray, Rc::downgrade(&alive)));
    state.tray_menu = Some((opened, kept));
}

// What a panel's menus need of this shell (`panel_menus`).
impl crate::panel_menus::PanelShell for State {
    fn settings(&self) -> &gevrek_ui::Settings {
        &self.settings
    }

    fn window_picture(&self, window: u64) -> Option<(u64, [usize; 2], &[u8])> {
        self.previews.get(&window).map(|(stamp, picture)| {
            (
                *stamp,
                [picture.width as usize, picture.height as usize],
                picture.rgba.as_slice(),
            )
        })
    }

    fn privacy_mark(&self) -> gevrek_model::settings::PrivacyMark {
        self.running
            .as_ref()
            .map(|(config, _)| config.desktop.shell.privacy.clone())
            .unwrap_or_default()
    }

    fn share_other(&mut self) {
        if let Some(sender) = &self.verdicts {
            sender.send(Message::ShareOther);
        }
    }

    fn end_sharing(&mut self) {
        let sessions: Vec<String> = self.casts.keys().cloned().collect();
        self.casts.clear();
        if let Some(portal) = &self.portal {
            for session in sessions {
                portal.share_closed(&session);
            }
        }
    }

    fn do_line(&self, doing: crate::panel::Doing) {
        crate::panel::carry_out_doing(
            doing,
            |command| self.link.send(Request::Dispatch(command)),
            |start| start_pinned(self, start, None),
        );
    }

    fn take_window_pictures(&self, windows: Vec<(u64, String)>) {
        let Some(sender) = self.verdicts.clone() else {
            return;
        };
        // (The compositor gives the pictures of every window at once;
        // each is a window's of the list by its title.)
        let _ = std::thread::Builder::new()
            .name("gevrek-thumbs".to_string())
            .spawn(move || {
                let all = crate::thumbs::take_all(420);
                for (window, title) in windows {
                    if let Some(picture) = all
                        .iter()
                        .find(|thumb| thumb.title == title && thumb.width > 0)
                    {
                        sender.send(Message::Preview(window, picture.clone()));
                    }
                }
            });
    }

    fn accent(&self) -> egui::Color32 {
        self.accent
    }

    fn dispatch(&self, command: String) {
        // (A line of a panel's menu: what of it is the shell's opens
        // on that panel's display.)
        if let Some(output) = &self.menu_from {
            asking_from(self, output, &command);
        }
        self.link.send(Request::Dispatch(command));
    }

    fn bars(&self) -> &[gevrek_model::settings::PanelProfile] {
        &self.bars
    }

    fn arranging(&self) -> Option<&str> {
        self.arranging.as_deref()
    }

    fn set_arranging(&mut self, panel: Option<String>) {
        self.arranging = panel;
    }

    fn redraw_panels(&self, control: &mut Control) {
        for id in self.panels.values() {
            control.redraw(*id);
        }
    }

    fn change_configuration(
        &mut self,
        change: &mut dyn FnMut(&mut gevrek_model::config::Config) -> bool,
    ) {
        if let Some((config, revision)) = self.running.clone() {
            let mut changed = config;
            if change(&mut changed) {
                self.link.send(Request::Apply {
                    config: Box::new(changed),
                    base_revision: revision,
                    client_id: "gevrek-shell".to_string(),
                });
            }
        }
    }

    // (Beside the shell: the sound server takes its moment. What the
    // sound is afterwards comes back as the others' news does.)
    fn output_chosen(&self, choose: Box<dyn FnOnce() -> bool + Send>) {
        let Some(sender) = self.verdicts.clone() else {
            return;
        };
        std::thread::spawn(move || {
            choose();
            sender.send(Message::System(crate::panel::SystemView::read()));
        });
    }
}

/// A display's name, a window's place on it (logical pixels from the
/// display's corner) and the display's size, each where it is known.
pub(super) type FocusedPlace = (
    Option<String>,
    Option<(f32, f32, f32, f32)>,
    Option<(f32, f32)>,
);

/// How long after a panel asked the window manager for something of
/// the shell's the shell's part of it is still taken for that panel's.
pub(super) const ASKED_FROM_PANEL: std::time::Duration = std::time::Duration::from_secs(2);

/// A panel on `output` sends the window manager `command`: where that
/// asks for something of the shell's, what the shell opens for it
/// opens on that display (`asked_output`).
pub(super) fn asking_from(state: &State, output: &str, command: &str) {
    if matches!(
        serde_json::from_str::<gevrek_model::command::DispatchCommand>(command),
        Ok(gevrek_model::command::DispatchCommand::Shell { .. })
    ) {
        *state.asked_from.borrow_mut() = Some((output.to_string(), Instant::now()));
    }
}

/// The display what the window manager asks of the shell now opens
/// on (`crate::panel::On`): the one of the panel it was pressed on a
/// moment ago, else the one with the keyboard. Never merely where the
/// pointer is.
pub(super) fn asked_output(state: &State) -> Option<String> {
    match state.asked_from.borrow_mut().take() {
        Some((output, when)) if when.elapsed() <= ASKED_FROM_PANEL => Some(output),
        _ => keyboard_output(state),
    }
}

/// The display with the keyboard's window, by its name.
pub(super) fn keyboard_output(state: &State) -> Option<String> {
    focused_place(state).0
}

/// The display that has the keyboard's window, and that window's
/// place on it (logical pixels from the display's corner).
pub(super) fn focused_place(state: &State) -> FocusedPlace {
    let Some(wm) = &state.wm else {
        return (None, None, None);
    };
    let monitors = wm["monitors"].as_array().cloned().unwrap_or_default();
    let Some(monitor) = monitors
        .iter()
        .find(|monitor| monitor["is_focused"].as_bool().unwrap_or(false))
        .or(monitors.first())
    else {
        return (None, None, None);
    };
    let name = monitor["connector"]
        .as_str()
        .filter(|name| !name.is_empty())
        .or_else(|| monitor["name"].as_str())
        .map(str::to_string);
    let number = |value: &serde_json::Value| value.as_f64().unwrap_or(0.0) as f32;
    let corner = (
        number(&monitor["position"]["x"]),
        number(&monitor["position"]["y"]),
    );
    let size = (
        number(&monitor["size"]["width"]),
        number(&monitor["size"]["height"]),
    );
    let window = monitor["workspaces"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|workspace| workspace["id"] == monitor["workspace"]["id"])
        .flat_map(|workspace| {
            workspace["detailed_windows"]
                .as_array()
                .cloned()
                .unwrap_or_default()
        })
        .find(|window| window["is_focused"].as_bool().unwrap_or(false))
        .map(|window| {
            (
                number(&window["position"]["x"]) - corner.0,
                number(&window["position"]["y"]) - corner.1,
                number(&window["size"]["width"]),
                number(&window["size"]["height"]),
            )
        });
    (name, window, Some(size))
}
