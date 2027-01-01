//! The screen shared with a program, and who may move the pointer.

use super::*;

/// Everything that is shared ends (the mark on the panel was
/// pressed): the streams stop, and the portal is told of each.
pub(super) fn end_sharing_all(state: &Rc<RefCell<State>>) {
    let mut state = state.borrow_mut();
    let sessions: Vec<String> = state.casts.keys().cloned().collect();
    state.casts.clear();
    if let Some(portal) = &state.portal {
        for session in sessions {
            portal.share_closed(&session);
        }
    }
}

/// The chooser of what to share: so many cards beside one another,
/// each this wide, with a picture this high above its name.
pub(super) const SHARE_COLUMNS: usize = 3;

pub(super) const SHARE_CARD: (f32, f32) = (236.0, 133.0);

pub(super) const SHARE_NAME: f32 = 42.0;

/// The size of the chooser for this many things to choose from: as
/// high as its rows of cards, up to three of them (more are scrolled).
pub(super) fn share_size(count: usize) -> (u32, u32) {
    let rows = count.div_ceil(SHARE_COLUMNS).clamp(1, 3) as f32;
    let width = 36.0 + SHARE_COLUMNS as f32 * (SHARE_CARD.0 + 10.0) + 6.0;
    let height = 150.0 + rows * (SHARE_CARD.1 + SHARE_NAME + 10.0);
    (width as u32, height as u32)
}

/// Where the choice goes from `chosen` by an arrow key among `count`
/// cards: `by` one to the side, or a row up or down.
pub(super) fn share_step(chosen: usize, count: usize, by: isize) -> usize {
    let to = chosen as isize + by;
    if to < 0 || to >= count as isize {
        chosen
    } else {
        to as usize
    }
}

/// The configuration asks for displays to be shared in buffers of
/// the graphics card.
pub(super) fn share_in_card(state: &State) -> bool {
    state
        .running
        .as_ref()
        .is_some_and(|(config, _)| config.desktop.platform.wayland.share_card_buffers)
}

/// Begin to share these things for a session: a stream for each, or
/// none at all when one of them cannot be had.
pub(super) fn begin_share(
    sources: &[&crate::screencast::Source],
    pointer: bool,
    beside: bool,
    session: &str,
    in_card: bool,
    sender: Option<gevrek_shellkit::layer::Sender<Message>>,
) -> Result<(Vec<crate::portal::Shared>, Vec<crate::screencast::Cast>), String> {
    let mut told = Vec::new();
    let mut casts = Vec::new();
    for (which, source) in sources.iter().enumerate() {
        use crate::screencast::Told;
        let (session, sender) = (session.to_string(), sender.clone());
        let cast = crate::screencast::start(&source.what, pointer, beside, in_card, move |told| {
            if let Some(sender) = &sender {
                sender.send(match told {
                    Told::Size(width, height) => {
                        Message::ShareSize(session.clone(), which, (width, height))
                    }
                    Told::Ended => Message::ShareEnded(session.clone()),
                });
            }
        })
        .map_err(|error| format!("{error:#}"))?;
        told.push(crate::portal::Shared {
            node: cast.node,
            size: cast.size,
            display: matches!(source.what, crate::screencast::What::Output(_)),
            output: match &source.what {
                crate::screencast::What::Output(name) => Some(name.clone()),
                crate::screencast::What::Window(_) => None,
            },
        });
        casts.push(cast);
    }
    Ok((told, casts))
}

/// The displays a choice of these things would be remembered as:
/// only displays are (a window is another one the next time).
pub(super) fn share_remembered(sources: &[&crate::screencast::Source]) -> Option<Vec<String>> {
    sources
        .iter()
        .map(|source| match &source.what {
            crate::screencast::What::Output(name) => Some(name.clone()),
            crate::screencast::What::Window(_) => None,
        })
        .collect()
}

/// An application asks for the screen: show what can be shared.
pub(super) fn open_share(
    state: &Rc<RefCell<State>>,
    ask: crate::portal::ShareAsk,
    control: &mut Control,
) {
    use crate::screencast::What;
    // One request at a time; a second one while the user chooses is
    // refused.
    if state.borrow().share.is_some() {
        log::debug!("a request to share the screen is refused: another is being chosen");
        let _ = ask.answer.send_blocking(None);
        return;
    }
    // (With a picture of each, taken now: the chooser is in none.)
    let sources = match crate::screencast::sources() {
        Ok(all) => share_offered(&all, ask.displays, ask.windows),
        Err(error) => {
            log::warn!("nothing can be shared: {error:#}");
            Vec::new()
        }
    };
    if sources.is_empty() {
        log::debug!("a request to share the screen is refused: there is nothing to share");
        let _ = ask.answer.send_blocking(None);
        tell(
            state,
            "No screen sharing",
            "There is nothing that could be shared.",
            control,
        );
        return;
    }
    // A choice that was remembered for this application: the same
    // displays again, unasked, while every one of them is there.
    let again: Option<Vec<&crate::screencast::Source>> = (!ask.remembered.is_empty())
        .then(|| {
            ask.remembered
                .iter()
                .map(|name| {
                    sources
                        .iter()
                        .find(|source| source.what == What::Output(name.clone()))
                })
                .collect()
        })
        .flatten();
    if let Some(again) = again {
        let sender = state.borrow().verdicts.clone();
        let in_card = share_in_card(&state.borrow());
        if let Ok((streams, casts)) = begin_share(
            &again,
            ask.pointer,
            ask.beside,
            &ask.session,
            in_card,
            sender,
        ) {
            log::debug!(
                "{} is given {} streams of the screen",
                ask.app,
                streams.len()
            );
            let _ = ask.answer.send_blocking(Some(crate::portal::Answer {
                streams,
                remember: Some(ask.remembered.clone()),
            }));
            state
                .borrow_mut()
                .casts
                .insert(ask.session.clone(), Sharing { ask, casts });
            // (The mark on the panel says that it is shared.)
            let state = state.borrow();
            for id in state.panels.values() {
                control.redraw(*id);
            }
            return;
        }
    }
    show_share(state, ask, sources, 0, None, control);
}

/// What of all there is can be chosen: displays, windows, or both.
/// (The shell's own surfaces are no windows; a window without a title
/// has nothing to be known by.)
pub(super) fn share_offered(
    all: &[crate::screencast::Source],
    displays: bool,
    windows: bool,
) -> Vec<crate::screencast::Source> {
    use crate::screencast::What;
    all.iter()
        .filter(|source| match source.what {
            What::Output(_) => displays,
            What::Window(_) => windows,
        })
        .filter(|source| !source.label.is_empty())
        .cloned()
        .collect()
}

/// What one stream that is shared now can show instead, and the card
/// of what it shows; with what its application asked for.
pub(super) fn share_others(
    state: &State,
    change: &ShareChange,
) -> Option<(
    crate::portal::ShareAsk,
    Vec<crate::screencast::Source>,
    usize,
)> {
    let (session, which) = change.streams.get(change.at)?;
    let sharing = state.casts.get(session)?;
    let cast = sharing.casts.get(*which)?;
    let ask = crate::portal::ShareAsk {
        several: false,
        may_remember: false,
        ..sharing.ask.clone()
    };
    let sources = share_offered(
        &change.all,
        ask.displays,
        ask.windows && !cast.displays_only,
    );
    let now = sources
        .iter()
        .position(|source| source.what == cast.what)
        .unwrap_or(0);
    Some((ask, sources, now))
}

/// Something else is to be shown in a sharing that runs: show what
/// there is, as when it was asked for.
pub(super) fn open_share_other(state: &Rc<RefCell<State>>, control: &mut Control) {
    if state.borrow().share.is_some() {
        return;
    }
    let streams: Vec<(String, usize)> = state
        .borrow()
        .casts
        .iter()
        .flat_map(|(session, sharing)| {
            (0..sharing.casts.len()).map(move |which| (session.clone(), which))
        })
        .collect();
    if streams.is_empty() {
        tell(
            state,
            "Nothing is shared",
            "No application is shown the screen now.",
            control,
        );
        return;
    }
    let all = match crate::screencast::sources() {
        Ok(all) => all,
        Err(error) => {
            log::warn!("nothing else can be shared: {error:#}");
            return;
        }
    };
    let change = ShareChange {
        streams,
        at: 0,
        all,
    };
    let found = share_others(&state.borrow(), &change);
    if let Some((ask, sources, now)) = found {
        show_share(state, ask, sources, now, Some(change), control);
    }
}

/// Open the chooser.
pub(super) fn show_share(
    state: &Rc<RefCell<State>>,
    ask: crate::portal::ShareAsk,
    sources: Vec<crate::screencast::Source>,
    chosen: usize,
    change: Option<ShareChange>,
    control: &mut Control,
) {
    let (width, height) = share_size(sources.len());
    let place = Place {
        name: "gevrek-share".to_string(),
        edge: Edge::Centre,
        level: Level::Overlay,
        width,
        height,
        reserve: false,
        overhang: 0,
        keyboard: Keyboard::Exclusive,
        margin: 0,
        output: None,
    };
    let drawn = Rc::clone(state);
    let mut fonts = false;
    let surface = control.open(place, move |ui, _| draw_share(&drawn, ui, &mut fonts));
    state.borrow_mut().share = Some(Share {
        surface,
        change,
        ask,
        marked: std::collections::BTreeSet::new(),
        remember: false,
        pictures: vec![None; sources.len()],
        sources,
        chosen,
        problem: String::new(),
    });
}

pub(super) fn draw_share(shared: &Rc<RefCell<State>>, ui: &mut egui::Ui, fonts: &mut bool) -> Flow {
    use crate::screencast::What;
    let context = ui.ctx().clone();
    let mut state = shared.borrow_mut();
    if !*fonts {
        theme::install_fonts_for(&context, &state.settings, gevrek_ui::fonts::Area::Dialogs);
        *fonts = true;
    }
    let palette = state.settings.resolve(egui::Theme::Dark, state.accent);
    theme::apply(&context, &palette, &state.settings);
    let sender = state.verdicts.clone();
    let in_card = share_in_card(&state);
    // The next of the streams that run, with what it can show.
    let on = context.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Tab));
    if let Some(mut share) = on.then(|| state.share.take()).flatten() {
        if let Some(change) = share
            .change
            .as_mut()
            .filter(|change| change.streams.len() > 1)
        {
            change.at = (change.at + 1) % change.streams.len();
            if let Some((ask, sources, now)) = share_others(&state, change) {
                share.ask = ask;
                share.pictures = vec![None; sources.len()];
                share.sources = sources;
                share.chosen = now;
            }
        }
        state.share = Some(share);
    }
    let state = &mut *state;
    let Some(share) = state.share.as_mut() else {
        return Flow::Close;
    };
    let pressed = |key| context.input_mut(|input| input.consume_key(egui::Modifiers::NONE, key));
    let mut refuse = pressed(egui::Key::Escape);
    let mut accept = pressed(egui::Key::Enter);
    let count = share.sources.len();
    let mut moved = false;
    if share.ask.several && pressed(egui::Key::Space) && !share.marked.remove(&share.chosen) {
        share.marked.insert(share.chosen);
    }
    // (The key for what the box at the bottom says.)
    if share.ask.may_remember && pressed(egui::Key::R) {
        share.remember = !share.remember;
    }
    for (key, by) in [
        (egui::Key::ArrowRight, 1),
        (egui::Key::ArrowLeft, -1),
        (egui::Key::ArrowDown, SHARE_COLUMNS as isize),
        (egui::Key::ArrowUp, -(SHARE_COLUMNS as isize)),
    ] {
        if pressed(key) {
            share.chosen = share_step(share.chosen, count, by);
            moved = true;
        }
    }
    egui::CentralPanel::default()
        .frame(
            egui::Frame::new()
                .fill(palette.surface)
                .stroke(egui::Stroke::new(1.0, palette.border_strong()))
                .corner_radius(14)
                .inner_margin(18),
        )
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(icons::SCREENCAST)
                        .size(22.0)
                        .color(palette.accent_fg()),
                );
                ui.label(
                    egui::RichText::new(if share.change.is_some() {
                        "Share something else"
                    } else {
                        "Share the screen"
                    })
                    .size(17.0)
                    .strong()
                    .color(palette.text),
                );
            });
            ui.add_space(4.0);
            let who = if share.ask.app.is_empty() {
                "An application".to_string()
            } else {
                share.ask.app.clone()
            };
            let words = match &share.change {
                None => format!("{who} asks to see what is on the screen."),
                Some(change) if change.streams.len() > 1 => format!(
                    "{who} sees what you choose from now on ({} of {}: Tab for the next).",
                    change.at + 1,
                    change.streams.len()
                ),
                Some(_) => format!("{who} sees what you choose from now on."),
            };
            ui.label(egui::RichText::new(words).color(palette.text));
            ui.add_space(8.0);
            let room = (ui.available_height() - 46.0).max(SHARE_CARD.1);
            egui::ScrollArea::vertical()
                .max_height(room)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(10.0, 10.0);
                    ui.horizontal_wrapped(|ui| {
                        for index in 0..count {
                            let source = &share.sources[index];
                            let (card, response) = ui.allocate_exact_size(
                                egui::vec2(SHARE_CARD.0, SHARE_CARD.1 + SHARE_NAME),
                                egui::Sense::click(),
                            );
                            let chosen = share.chosen == index;
                            let painter = ui.painter();
                            painter.rect_filled(
                                card,
                                10,
                                if chosen {
                                    palette.accent.gamma_multiply(0.22)
                                } else if response.hovered() {
                                    palette.text.gamma_multiply(0.08)
                                } else {
                                    palette.text.gamma_multiply(0.04)
                                },
                            );
                            painter.rect_stroke(
                                card,
                                10,
                                egui::Stroke::new(
                                    if chosen { 2.0 } else { 1.0 },
                                    if chosen {
                                        palette.accent
                                    } else {
                                        palette.border
                                    },
                                ),
                                egui::StrokeKind::Inside,
                            );
                            // The picture, whole, in the card's upper part.
                            let frame = egui::Rect::from_min_size(
                                card.min + egui::vec2(8.0, 8.0),
                                egui::vec2(SHARE_CARD.0 - 16.0, SHARE_CARD.1 - 12.0),
                            );
                            let icon = match source.what {
                                What::Output(_) => icons::MONITOR,
                                What::Window(_) => icons::APP_WINDOW,
                            };
                            match &source.preview {
                                Some(preview) if preview.width > 0 && preview.height > 0 => {
                                    let texture = share.pictures[index].get_or_insert_with(|| {
                                        let image = egui::ColorImage::from_rgba_unmultiplied(
                                            [preview.width as usize, preview.height as usize],
                                            &preview.rgba,
                                        );
                                        context.load_texture(
                                            format!("share-{index}"),
                                            image,
                                            egui::TextureOptions::LINEAR,
                                        )
                                    });
                                    let by = (frame.width() / preview.width as f32)
                                        .min(frame.height() / preview.height as f32);
                                    let place = egui::Rect::from_center_size(
                                        frame.center(),
                                        egui::vec2(
                                            preview.width as f32 * by,
                                            preview.height as f32 * by,
                                        ),
                                    );
                                    let whole = egui::Rect::from_min_max(
                                        egui::pos2(0.0, 0.0),
                                        egui::pos2(1.0, 1.0),
                                    );
                                    painter.image(texture.id(), place, whole, egui::Color32::WHITE);
                                }
                                // No picture could be taken: its sign.
                                _ => {
                                    painter.text(
                                        frame.center(),
                                        egui::Align2::CENTER_CENTER,
                                        icon,
                                        egui::FontId::proportional(40.0),
                                        palette.muted,
                                    );
                                }
                            }
                            // Its name, and a window's program under it.
                            let words = egui::Rect::from_min_max(
                                egui::pos2(card.left() + 10.0, frame.bottom() + 2.0),
                                egui::pos2(card.right() - 10.0, card.bottom() - 4.0),
                            );
                            let cut = painter.with_clip_rect(words);
                            cut.text(
                                words.left_top() + egui::vec2(0.0, 2.0),
                                egui::Align2::LEFT_TOP,
                                format!("{icon}  {}", source.label),
                                egui::FontId::proportional(13.5),
                                palette.text,
                            );
                            if !source.detail.is_empty() {
                                cut.text(
                                    words.left_top() + egui::vec2(0.0, 21.0),
                                    egui::Align2::LEFT_TOP,
                                    &source.detail,
                                    egui::FontId::proportional(11.5),
                                    palette.muted,
                                );
                            }
                            if chosen && moved {
                                ui.scroll_to_rect(card, None);
                            }
                            // Marked to be shared, where several may be.
                            if share.marked.contains(&index) {
                                let badge = card.right_top() + egui::vec2(-18.0, 18.0);
                                painter.circle_filled(badge, 11.0, palette.accent);
                                painter.text(
                                    badge,
                                    egui::Align2::CENTER_CENTER,
                                    icons::CHECK,
                                    egui::FontId::proportional(13.0),
                                    theme::readable(egui::Color32::BLACK, palette.accent, 4.5),
                                );
                            }
                            if response.clicked() {
                                share.chosen = index;
                                if share.ask.several && !share.marked.remove(&index) {
                                    share.marked.insert(index);
                                }
                            }
                            if response.double_clicked() {
                                accept = true;
                            }
                        }
                    });
                });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if !share.problem.is_empty() {
                    ui.label(egui::RichText::new(&share.problem).color(palette.error));
                } else if share.ask.may_remember {
                    // (Only displays are remembered: said where a
                    // window is among what is chosen.)
                    ui.checkbox(&mut share.remember, "Do not ask this application again (R)")
                        .on_hover_text("Holds for displays; a window is asked for every time.");
                } else if share.ask.several {
                    ui.label(
                        egui::RichText::new("Several can be chosen: Space marks one.")
                            .color(palette.muted),
                    );
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                    if ui.button("Share").clicked() {
                        accept = true;
                    }
                    let no = if share.change.is_some() {
                        "Leave it"
                    } else {
                        "Refuse"
                    };
                    if ui.button(no).clicked() {
                        refuse = true;
                    }
                });
            });
        });
    if refuse {
        if let Some(share) = state.share.take() {
            if share.change.is_none() {
                log::debug!("the screen is not shared with {}: refused", share.ask.app);
                let _ = share.ask.answer.send_blocking(None);
            }
        }
        return Flow::Close;
    }
    if let (true, Some(change)) = (accept, &share.change) {
        let what = share
            .sources
            .get(share.chosen)
            .map(|source| source.what.clone());
        let cast = change.streams.get(change.at).and_then(|(session, which)| {
            state
                .casts
                .get_mut(session)
                .and_then(|sharing| sharing.casts.get_mut(*which))
        });
        // (It may have ended while it was chosen.)
        if let (Some(what), Some(cast)) = (what, cast) {
            if cast.what != what {
                cast.show(what);
            }
        }
        state.share = None;
        return Flow::Close;
    }
    if accept {
        // What is marked, or the one that is chosen.
        let which: Vec<usize> = if share.marked.is_empty() {
            vec![share.chosen]
        } else {
            share.marked.iter().copied().collect()
        };
        let chosen: Vec<&crate::screencast::Source> = which
            .iter()
            .filter_map(|index| share.sources.get(*index))
            .collect();
        if chosen.is_empty() {
            return Flow::Continue;
        }
        let session = share.ask.session.clone();
        match begin_share(
            &chosen,
            share.ask.pointer,
            share.ask.beside,
            &session,
            in_card,
            sender,
        ) {
            Ok((streams, casts)) => {
                let remember = share.remember.then(|| share_remembered(&chosen)).flatten();
                if let Some(Share { ask, .. }) = state.share.take() {
                    let _ = ask
                        .answer
                        .send_blocking(Some(crate::portal::Answer { streams, remember }));
                    state.casts.insert(session, Sharing { ask, casts });
                }
                return Flow::Close;
            }
            Err(why) => {
                log::warn!("not shared: {why}");
                share.problem = why;
            }
        }
    }
    Flow::Continue
}

/// What an application that asks to control the desktop would do,
/// in words, by the devices it asks for.
pub(super) fn control_words(devices: u32) -> &'static str {
    use crate::portal::{KEYBOARD, POINTER};
    match (devices & POINTER != 0, devices & KEYBOARD != 0) {
        (true, false) => "move the pointer and press its buttons",
        (false, true) => "type on the keyboard",
        _ => "move the pointer and type on the keyboard",
    }
}

/// An application asks (through the portal) to control the desktop:
/// the user is asked, every time. One question at a time; a second
/// one meanwhile is refused.
pub(super) fn open_control(
    state: &Rc<RefCell<State>>,
    ask: crate::portal::ControlAsk,
    control: &mut Control,
) {
    if state.borrow().control_ask.is_some() {
        log::debug!("a request to control the desktop is refused: another is asked");
        let _ = ask.answer.send_blocking(false);
        return;
    }
    log::debug!("the question whether the desktop may be controlled is opened");
    let place = Place {
        name: "gevrek-control".to_string(),
        edge: Edge::Centre,
        level: Level::Overlay,
        width: 460,
        height: 190,
        reserve: false,
        overhang: 0,
        keyboard: Keyboard::Exclusive,
        margin: 0,
        output: None,
    };
    let drawn = Rc::clone(state);
    let mut fonts = false;
    let surface = control.open(place, move |ui, _| draw_control(&drawn, ui, &mut fonts));
    state.borrow_mut().control_ask = Some((surface, ask));
}

/// The question: Escape (or its button) refuses; only the button
/// that says so allows, no key does.
pub(super) fn draw_control(
    shared: &Rc<RefCell<State>>,
    ui: &mut egui::Ui,
    fonts: &mut bool,
) -> Flow {
    let context = ui.ctx().clone();
    let mut state = shared.borrow_mut();
    if !*fonts {
        theme::install_fonts_for(&context, &state.settings, gevrek_ui::fonts::Area::Dialogs);
        *fonts = true;
    }
    let palette = state.settings.resolve(egui::Theme::Dark, state.accent);
    theme::apply(&context, &palette, &state.settings);
    let Some((_, ask)) = state.control_ask.as_ref() else {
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
                egui::RichText::new("Control of the desktop")
                    .size(17.0)
                    .strong()
                    .color(palette.text),
            );
            ui.add_space(6.0);
            let who = if ask.app.is_empty() {
                "An application".to_string()
            } else {
                ask.app.clone()
            };
            ui.label(
                egui::RichText::new(format!(
                    "{who} asks to {}, as if it sat at this machine.",
                    control_words(ask.devices)
                ))
                .color(palette.text),
            );
            ui.add_space(4.0);
            ui.label(
                egui::RichText::new("It can do so until it ends, or is closed.")
                    .color(palette.muted),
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
    if let Some((_, ask)) = state.control_ask.take() {
        log::debug!(
            "{} may {}control the desktop",
            ask.app,
            if said { "" } else { "not " }
        );
        let _ = ask.answer.send_blocking(said);
    }
    Flow::Close
}
