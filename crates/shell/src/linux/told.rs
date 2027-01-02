//! What is told: messages, the display of the volume, what waits.

use super::*;

pub(super) fn tell(state: &Rc<RefCell<State>>, summary: &str, body: &str, control: &mut Control) {
    tell_for(state, summary, body, -1, control);
}

/// The same; `stay_ms`: how long it stays (0: until it is pressed;
/// less: the usual time).
pub(super) fn tell_for(
    state: &Rc<RefCell<State>>,
    summary: &str,
    body: &str,
    stay_ms: i32,
    control: &mut Control,
) {
    {
        let state = state.borrow();
        if let Some(command) = state.triggers.notified("gevrek", summary, body) {
            state.link.send(Request::Dispatch(command));
        }
    }
    note(state, "gevrek", summary, body, stay_ms, control);
}

/// The same, of `from`: gevrek, or another machine.
pub(super) fn note(
    state: &Rc<RefCell<State>>,
    from: &str,
    summary: &str,
    body: &str,
    stay_ms: i32,
    control: &mut Control,
) {
    // (For the usual time, `desktop.shell.notifications.stay_seconds`,
    // as on Windows: it stayed five seconds whatever was set.)
    state
        .borrow_mut()
        .notes
        .tell(from, summary, body, stay_ms, Instant::now());
    show_notes(state, control);
}

/// How long the on-screen display stays after the last key.
pub(super) const OSD_STAY: std::time::Duration = crate::osd::STAY;

/// A key of the keyboard's top row: do it, and say what was done.
pub(super) fn key_action(state: &Rc<RefCell<State>>, action: &str, control: &mut Control) {
    use gevrek_system::sound::{self, Device};
    let level_of = Osd::sound;
    let player =
        |ask: crate::media::Ask, icon: &'static str, words: &str| match crate::media::tell(ask) {
            Some(name) => Osd::words(icon, format!("{words}: {name}")),
            None => Osd::words(icon, "Nothing is playing"),
        };
    let osd = match action {
        "volume_up" => level_of(Device::Speaker, sound::change(Device::Speaker, 5)),
        "volume_down" => level_of(Device::Speaker, sound::change(Device::Speaker, -5)),
        "volume_mute" => level_of(Device::Speaker, sound::toggle_mute(Device::Speaker)),
        "mic_mute" => level_of(Device::Microphone, sound::toggle_mute(Device::Microphone)),
        "media_play_pause" => player(
            crate::media::Ask::PlayPause,
            icons::PLAY_PAUSE,
            "Play or pause",
        ),
        "media_next" => player(crate::media::Ask::Next, icons::SKIP_FORWARD, "Next"),
        "media_previous" => player(crate::media::Ask::Previous, icons::SKIP_BACK, "Previous"),
        "media_stop" => player(crate::media::Ask::Stop, icons::STOP, "Stop"),
        "brightness_up" => Osd::brightness(gevrek_system::brightness::change(5)),
        "brightness_down" => Osd::brightness(gevrek_system::brightness::change(-5)),
        // What the shell does not do yet is left alone, without a word.
        _ => return,
    };
    // (The volume is changed either way; shown unless the
    // configuration leaves that to something else.)
    if action.starts_with("volume_") && !state.borrow().show_volume {
        return;
    }
    show_osd(state, osd, control);
}

/// Say something at the bottom of the display for a moment.
/// To what waits for the person, or back (`ShellAction::NextWaiting`), with
/// what beacon's panes do now.
pub(super) fn next_waiting(
    state: &Rc<RefCell<State>>,
    panes: &[crate::programs::Program],
    control: &mut Control,
) {
    use crate::programs::{self, Step};
    let step = {
        let mut state = state.borrow_mut();
        let state = &mut *state;
        let Some(wm) = state.wm.as_ref() else {
            return;
        };
        let programs = programs::all(Some(wm), panes);
        state.waiting_round.next(wm, &programs, Instant::now())
    };
    log::debug!("to what waits: {step:?}");
    let dispatch = |command| state.borrow().link.send(Request::Dispatch(command));
    match step {
        Step::To(place) => programs::go(&place, dispatch),
        Step::Back(window) => dispatch(crate::panel::go_to_window(window)),
        Step::Nothing => show_osd(
            state,
            Osd::words(icons::BELL, "Nothing waits for you"),
            control,
        ),
    }
}

/// The question that waits the longest, in a box that has the keyboard:
/// asked for by the key that goes to what waits. Whether there is one.
pub(super) fn answer_question(state: &Rc<RefCell<State>>, control: &mut Control) -> bool {
    use crate::questions::{draw_box, InBox, LOOK};
    let Some((card, words)) = state.borrow().questions.first() else {
        return false;
    };
    if let Some(id) = state.borrow_mut().question_box.take() {
        if control.is_open(id) {
            control.close(id);
        }
    }
    let (width, height) = words.box_size();
    let surface = Place {
        name: "gevrek-question".to_string(),
        edge: Edge::Centre,
        level: Level::Overlay,
        width,
        height,
        reserve: false,
        overhang: 0,
        keyboard: Keyboard::Exclusive,
        margin: 0,
        output: keyboard_output(&state.borrow()),
    };
    let shared = Rc::clone(state);
    let (mut fonts, mut yes) = (false, false);
    let id = control.open(surface, move |ui, control| {
        let context = ui.ctx().clone();
        {
            let mut state = shared.borrow_mut();
            let state = &mut *state;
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
            // (Answered on its card meanwhile, or nobody waits for it.)
            if !state.questions.waits(card) {
                state.question_box = None;
                return Flow::Close;
            }
            let (done, height) = draw_box(ui, &palette, &words, &mut yes);
            if let Some(id) = state.question_box {
                control.resize(id, width, height);
            }
            match done {
                Some(InBox::Answer(yes)) => {
                    state.notes.remove(card);
                    let told = state.questions.pressed(card, yes.then_some("yes"));
                    if let Some(told) = told {
                        state.link.send(Request::Dispatch(told));
                    }
                    state.question_box = None;
                }
                Some(InBox::Later) => {
                    state.question_box = None;
                    return Flow::Close;
                }
                None => {
                    context.request_repaint_after(LOOK);
                    return Flow::Continue;
                }
            }
        }
        // (Its card goes with it.)
        show_notes(&shared, control);
        Flow::Close
    });
    state.borrow_mut().question_box = Some(id);
    true
}

/// The key for it was pressed: beacon's panes are known while a panel shows
/// them, else beacon is asked first.
pub(super) fn ask_next_waiting(state: &Rc<RefCell<State>>, control: &mut Control) {
    if answer_question(state, control) {
        return;
    }
    let known = {
        let state = state.borrow();
        let followed = state
            .extras_watch
            .as_ref()
            .is_some_and(|watch| watch.wanted().programs);
        followed.then(|| state.beacon.clone())
    };
    if let Some(panes) = known {
        return next_waiting(state, &panes, control);
    }
    let sender = state.borrow().extras_sender.clone();
    if let Some(sender) = sender {
        crate::programs::ask(move |panes| {
            sender.send(Message::Waiting(panes));
        });
    }
}

/// The key for it was pressed: listen, or write down what was heard.
pub(super) fn dictate(state: &Rc<RefCell<State>>) {
    let mut state = state.borrow_mut();
    if let Some(dictation) = &state.dictation {
        dictation.end();
        return;
    }
    let Some(sender) = state.verdicts.clone() else {
        return;
    };
    let hearing = state.hearing.clone();
    let tell = move |step| {
        sender.send(Message::Dictation(step));
    };
    state.dictation = Some(gevrek_system::dictation::Dictation::start(hearing, tell));
}

pub(super) fn dictation_step(
    state: &Rc<RefCell<State>>,
    step: gevrek_system::dictation::Step,
    control: &mut Control,
) {
    {
        let mut state = state.borrow_mut();
        if step.is_last() {
            state.dictation = None;
        }
        if let (gevrek_system::dictation::Step::Copy(text), Some(clipboard)) =
            (&step, &state.clipboard)
        {
            clipboard.put(text);
        }
    }
    match Osd::dictation(&step) {
        Some((osd, stay)) => show_osd_for(state, osd, stay, control),
        None => hide_osd(state, control),
    }
}

/// What is said at the bottom of the display goes.
pub(super) fn hide_osd(state: &Rc<RefCell<State>>, control: &mut Control) {
    if let Some((id, _, until)) = state.borrow_mut().osd.as_mut() {
        *until = Instant::now();
        control.redraw(*id);
    }
}

pub(super) fn show_osd(state: &Rc<RefCell<State>>, osd: Osd, control: &mut Control) {
    show_osd_for(state, osd, OSD_STAY, control);
}

pub(super) fn show_osd_for(
    state: &Rc<RefCell<State>>,
    osd: Osd,
    stay: std::time::Duration,
    control: &mut Control,
) {
    let until = Instant::now() + stay;
    let open = state
        .borrow()
        .osd
        .as_ref()
        .map(|(id, ..)| *id)
        .filter(|id| control.is_open(*id));
    match open {
        Some(id) => {
            state.borrow_mut().osd = Some((id, osd, until));
            control.redraw(id);
        }
        None => {
            log::debug!("the on-screen display is opened");
            let place = Place {
                name: "gevrek-osd".to_string(),
                edge: Edge::Bottom,
                level: Level::Overlay,
                width: crate::osd::SIZE.0,
                height: crate::osd::SIZE.1,
                reserve: false,
                overhang: 0,
                keyboard: Keyboard::Never,
                margin: crate::osd::MARGIN,
                output: None,
            };
            let shared = Rc::clone(state);
            let mut fonts = false;
            let id = control.open(place, move |ui, _| draw_osd(&shared, ui, &mut fonts));
            state.borrow_mut().osd = Some((id, osd, until));
        }
    }
}

pub(super) fn draw_osd(shared: &Rc<RefCell<State>>, ui: &mut egui::Ui, fonts: &mut bool) -> Flow {
    let context = ui.ctx().clone();
    let mut state = shared.borrow_mut();
    if !*fonts {
        theme::install_fonts_for(&context, &state.settings, gevrek_ui::fonts::Area::Osd);
        *fonts = true;
    }
    let palette = state.settings.resolve(egui::Theme::Dark, state.accent);
    theme::apply(&context, &palette, &state.settings);
    let Some((_, osd, until)) = state.osd.clone() else {
        return Flow::Close;
    };
    let left = until.saturating_duration_since(Instant::now());
    if left.is_zero() {
        state.osd = None;
        return Flow::Close;
    }
    context.request_repaint_after(left + std::time::Duration::from_millis(20));
    crate::osd::draw(ui, &palette, &osd);
    Flow::Continue
}

pub(super) fn throw_confetti(state: &Rc<RefCell<State>>, control: &mut Control) {
    let (accent, still) = {
        let state = state.borrow();
        (state.accent, state.settings.reduce_motion)
    };
    if still {
        return;
    }
    let begun = Instant::now();
    control.open(
        crate::confetti::place(),
        move |ui, _| match crate::confetti::draw(ui, begun, accent) {
            true => Flow::Continue,
            false => Flow::Close,
        },
    );
}

/// Every notification on the screen goes, as if each had been pressed
/// away: whoever sent it is told. (Not a question: somebody waits for
/// its answer.)
pub(super) fn put_notes_away(state: &Rc<RefCell<State>>) {
    let mut state = state.borrow_mut();
    while let Some(id) = state.notes.first_to_put_away() {
        state.notes.remove(id);
        if state.portal_ids.remove(&id).is_some() {
            state.portal_notes.retain(|_, known| *known != id);
        } else if let Some(to_bus) = &state.to_bus {
            let _ = to_bus.send(ToBus::Closed(id, Gone::Dismissed));
        }
    }
}

/// A program asks something (`gevrek confirm`): its card, and word that it is
/// there.
pub(super) fn ask(state: &Rc<RefCell<State>>, fields: &[(String, String)], control: &mut Control) {
    {
        let mut state = state.borrow_mut();
        let state = &mut *state;
        let told = state
            .questions
            .asked(&mut state.notes, fields, Instant::now());
        if let Some(told) = told {
            state.link.send(Request::Dispatch(told));
        }
    }
    show_notes(state, control);
}

/// Bring the notifications' surface in line with the stack: open it,
/// give it the size for what is shown, draw it again.
pub(super) fn show_notes(state: &Rc<RefCell<State>>, control: &mut Control) {
    let (surface, height, empty, corner) = {
        let state = state.borrow();
        (
            state.notes_surface,
            notes_height(&state.notes),
            state.notes.is_empty(),
            state.notes_corner,
        )
    };
    match surface {
        Some(id) if control.is_open(id) => {
            if !empty {
                control.resize(id, NOTE_WIDTH, height);
            }
            control.redraw(id);
        }
        _ if empty => {}
        _ => {
            log::debug!("the notifications' surface is opened");
            let place = Place {
                name: "gevrek-notifications".to_string(),
                edge: {
                    use gevrek_model::settings::NotificationCorner as Corner;
                    match corner {
                        Corner::TopRight => Edge::TopRight,
                        Corner::TopLeft => Edge::TopLeft,
                        Corner::BottomRight => Edge::BottomRight,
                        Corner::BottomLeft => Edge::BottomLeft,
                    }
                },
                level: Level::Overlay,
                width: NOTE_WIDTH,
                height,
                reserve: false,
                overhang: 0,
                keyboard: Keyboard::Never,
                margin: 12,
                output: None,
            };
            let shared = Rc::clone(state);
            let mut fonts = false;
            let id = control.open(place, move |ui, control| {
                draw_notes(&shared, ui, control, &mut fonts)
            });
            state.borrow_mut().notes_surface = Some(id);
        }
    }
}

/// Put what a notification says on the clipboard (its button on a
/// card, or in the list of what arrived).
pub(super) fn copy_note(state: &State, id: u32) {
    if let (Some(words), Some(clipboard)) = (state.notes.words(id), &state.clipboard) {
        // (Which one, never what it says.)
        log::debug!("what notification {id} says is copied");
        clipboard.put(&words);
    }
}

pub(super) fn draw_notes(
    shared: &Rc<RefCell<State>>,
    ui: &mut egui::Ui,
    control: &mut Control,
    fonts: &mut bool,
) -> Flow {
    let context = ui.ctx().clone();
    let mut state = shared.borrow_mut();
    if !*fonts {
        theme::install_fonts_for(
            &context,
            &state.settings,
            gevrek_ui::fonts::Area::Notifications,
        );
        *fonts = true;
    }
    let palette = state.settings.resolve(egui::Theme::Dark, state.accent);
    theme::apply(&context, &palette, &state.settings);
    let now = Instant::now();
    let before = state.notes.shown().len();
    {
        let state = &mut *state;
        let is_there = gevrek_system::processes::is_running;
        state.questions.tidy(&mut state.notes, is_there);
    }
    // Those whose time is over go, and their senders are told.
    for id in state.notes.expire(now) {
        if let Some(to_bus) = &state.to_bus {
            let _ = to_bus.send(ToBus::Closed(id, Gone::Expired));
        }
    }
    let pressed =
        crate::notifications::draw_cards(ui, &palette, &state.notes, state.clipboard.is_some());
    // What one says, onto the clipboard: the card stays.
    if let Some(Pressed::Copy(id)) = &pressed {
        copy_note(&state, *id);
    }
    let dismissed = matches!(pressed, Some(Pressed::Gone(..)));
    if let Some(Pressed::Gone(id, action)) = pressed {
        state.notes.remove(id);
        // A question's answer is told to who asked.
        if let Some(told) = state.questions.pressed(id, action.as_deref()) {
            state.link.send(Request::Dispatch(told));
        }
        // One that came through the portal: its application is told
        // there, in its own words.
        if let Some((app, name, default)) = state.portal_ids.remove(&id) {
            state.portal_notes.retain(|_, known| *known != id);
            let chosen = match action.as_deref() {
                Some("default") => default,
                other => other.map(str::to_string),
            };
            if let (Some(chosen), Some(portal)) = (chosen, &state.portal) {
                portal.chose(&app, &name, &chosen);
            }
        } else if let Some(to_bus) = &state.to_bus {
            if let Some(key) = action {
                let _ = to_bus.send(ToBus::Action(id, key));
            }
            let _ = to_bus.send(ToBus::Closed(id, Gone::Dismissed));
        }
    }
    if state.notes.is_empty() {
        state.notes_surface = None;
        return Flow::Close;
    }
    if state.notes.shown().len() != before || dismissed {
        if let Some(id) = state.notes_surface {
            control.resize(id, NOTE_WIDTH, notes_height(&state.notes));
        }
        context.request_repaint();
    }
    // (Who asked a question may go without a word.)
    if !state.questions.is_empty() {
        context.request_repaint_after(crate::questions::LOOK);
    }
    // Drawn again when the next one's time is over.
    if let Some(next) = state.notes.next_expiry() {
        context.request_repaint_after(
            next.saturating_duration_since(now) + std::time::Duration::from_millis(30),
        );
    }
    Flow::Continue
}
