//! A password asked for, by the agent.

use super::*;

/// polkit asks for the user's word, or takes a request back.
pub(super) fn from_agent(
    state: &Rc<RefCell<State>>,
    message: crate::polkit::FromAgent,
    control: &mut Control,
) {
    match message {
        crate::polkit::FromAgent::Begin(ask) => {
            state.borrow_mut().auth_waiting.push(ask);
            next_auth(state, control);
        }
        crate::polkit::FromAgent::Cancel(cookie) => {
            let mut shared = state.borrow_mut();
            shared.auth_waiting.retain(|ask| ask.cookie != cookie);
            if shared
                .auth
                .as_ref()
                .is_some_and(|auth| auth.ask.cookie == cookie)
            {
                if let Some(auth) = shared.auth.take() {
                    control.close(auth.surface);
                }
            }
            drop(shared);
            next_auth(state, control);
        }
    }
}

/// Show the next request that waits, when none is shown.
pub(super) fn next_auth(state: &Rc<RefCell<State>>, control: &mut Control) {
    let mut shared = state.borrow_mut();
    if shared.auth.is_some() || shared.auth_waiting.is_empty() {
        return;
    }
    let ask = shared.auth_waiting.remove(0);
    log::debug!("the authentication dialog is opened for {}", ask.user);
    let place = Place {
        name: "gevrek-authentication".to_string(),
        edge: Edge::Centre,
        level: Level::Overlay,
        width: 520,
        height: 236,
        reserve: false,
        overhang: 0,
        keyboard: Keyboard::Exclusive,
        margin: 0,
        output: None,
    };
    let drawn = Rc::clone(state);
    let mut fonts = false;
    let surface = control.open(place, move |ui, _| draw_auth(&drawn, ui, &mut fonts));
    let (user, cookie) = (ask.user.clone(), ask.cookie.clone());
    shared.auth = Some(Auth {
        surface,
        ask,
        password: String::new(),
        checking: true,
        asked: None,
        first: true,
        beside: false,
        was_asked: false,
        said: String::new(),
        problem: String::new(),
    });
    let sender = shared.verdicts.clone();
    drop(shared);
    auth_check(state, user, cookie, None, sender);
}

/// Have the system check the user for the request that is shown: on
/// a thread of its own, which asks the dialog what the system asks
/// and tells it what the system says. With a password that was
/// `typed` already it is the check beside the first.
pub(super) fn auth_check(
    state: &Rc<RefCell<State>>,
    user: String,
    cookie: String,
    typed: Option<String>,
    sender: Option<gevrek_shellkit::layer::Sender<Message>>,
) {
    let Some(sender) = sender else {
        return;
    };
    let beside = typed.is_some();
    let (asks, says, ends) = (sender.clone(), sender.clone(), sender);
    let (asked_for, said_for, ended_for) = (cookie.clone(), cookie.clone(), cookie.clone());
    let spawned = std::thread::Builder::new()
        .name("gevrek-auth-check".to_string())
        .spawn(move || {
            let ask = |question: &str, seen: bool| {
                let (answer, typed) = std::sync::mpsc::channel();
                asks.send(Message::AuthAsks {
                    cookie: asked_for.clone(),
                    question: question.to_string(),
                    seen,
                    answer,
                });
                typed.recv().ok().flatten()
            };
            let say = |text: &str| {
                says.send(Message::AuthSays {
                    cookie: said_for.clone(),
                    text: text.to_string(),
                });
            };
            let verdict = match typed {
                Some(typed) => {
                    let ask = crate::polkit::typed_before(typed, ask);
                    crate::polkit::check(&user, &cookie, ask, say)
                }
                None => crate::polkit::check(&user, &cookie, ask, say),
            };
            ends.send(Message::Verdict(ended_for, beside, verdict));
        });
    if spawned.is_err() {
        if let Some(auth) = state.borrow_mut().auth.as_mut() {
            if beside {
                auth.beside = false;
            } else {
                auth.first = false;
            }
            auth.checking = false;
            auth.problem = "The check could not be started.".to_string();
        }
    }
}

/// polkit's helper answered the password that was given.
pub(super) fn auth_verdict(
    state: &Rc<RefCell<State>>,
    cookie: &str,
    beside: bool,
    verdict: crate::polkit::Verdict,
    control: &mut Control,
) {
    let again = {
        let mut shared = state.borrow_mut();
        let sender = shared.verdicts.clone();
        // (The verdict of a request that is not shown any more is
        // nobody's.)
        let Some(auth) = shared
            .auth
            .as_mut()
            .filter(|auth| auth.ask.cookie == cookie)
        else {
            return;
        };
        if beside {
            auth.beside = false;
        } else {
            auth.first = false;
        }
        // (The other check may still run, and what it asks stays
        // asked: only the last to end leaves nothing asked.)
        let other = auth.first || auth.beside;
        if !other {
            auth.checking = false;
            auth.asked = None;
        }
        match verdict {
            crate::polkit::Verdict::Yes => {
                log::debug!("the authentication of {} held", auth.ask.user);
                let _ = auth.ask.answer.send_blocking(true);
                let surface = auth.surface;
                shared.auth = None;
                control.close(surface);
                None
            }
            // The password given beside was not right: the first
            // check still waits (for its finger), and another
            // password may be typed.
            crate::polkit::Verdict::No(said) if beside && auth.first => {
                auth.problem = if said.is_empty() {
                    "That was not right.".to_string()
                } else {
                    said
                };
                if auth.asked.is_none() {
                    auth.was_asked = false;
                }
                control.redraw(auth.surface);
                None
            }
            // The first check gave up while a password is checked
            // beside it: that one's verdict is waited for.
            crate::polkit::Verdict::No(_) if other => None,
            // Not right: said, and the system asks once more.
            crate::polkit::Verdict::No(said) => {
                auth.problem = if said.is_empty() {
                    "That was not right.".to_string()
                } else {
                    said
                };
                auth.said.clear();
                control.redraw(auth.surface);
                // (A password given beside was an answer too.)
                if std::mem::take(&mut auth.was_asked) || beside {
                    auth.checking = true;
                    auth.first = true;
                    Some((auth.ask.user.clone(), auth.ask.cookie.clone(), sender))
                } else {
                    None
                }
            }
            crate::polkit::Verdict::Refused => None,
            crate::polkit::Verdict::Broken(why) => {
                auth.problem = why;
                control.redraw(auth.surface);
                None
            }
        }
    };
    if let Some((user, cookie, sender)) = again {
        auth_check(state, user, cookie, None, sender);
    }
    next_auth(state, control);
}

pub(super) fn draw_auth(shared: &Rc<RefCell<State>>, ui: &mut egui::Ui, fonts: &mut bool) -> Flow {
    let context = ui.ctx().clone();
    let mut state = shared.borrow_mut();
    if !*fonts {
        theme::install_fonts_for(&context, &state.settings, gevrek_ui::fonts::Area::Dialogs);
        *fonts = true;
    }
    let palette = state.settings.resolve(egui::Theme::Dark, state.accent);
    theme::apply(&context, &palette, &state.settings);
    let Some(auth) = state.auth.as_mut() else {
        return Flow::Close;
    };
    let mut submit = false;
    let mut dismiss =
        context.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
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
                    egui::RichText::new(icons::SHIELD_CHECK)
                        .size(22.0)
                        .color(palette.accent_fg()),
                );
                ui.label(
                    egui::RichText::new("Your word is needed")
                        .size(17.0)
                        .strong()
                        .color(palette.text),
                );
            });
            ui.add_space(4.0);
            ui.add(
                egui::Label::new(egui::RichText::new(&auth.ask.message).color(palette.text)).wrap(),
            );
            ui.label(
                egui::RichText::new(&auth.ask.action)
                    .size(11.5)
                    .monospace()
                    .color(palette.faint),
            );
            ui.add_space(10.0);
            // What the system asks, in its words (its usual
            // question for a password is said with whose it is).
            let (question, seen) = match &auth.asked {
                Some((question, seen, _)) => (
                    crate::polkit::question_shown(question, &auth.ask.user),
                    *seen,
                ),
                None => (format!("Password of {}", auth.ask.user), false),
            };
            // (While a finger is waited for a password may be typed
            // all the same.)
            let asking = auth.asked.is_some() || auth.may_go_beside();
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(question).color(palette.muted));
                let field_id = egui::Id::unique("gevrek authentication password");
                if asking {
                    ui.memory_mut(|memory| memory.request_focus(field_id));
                }
                ui.add_enabled(
                    asking,
                    egui::TextEdit::singleline(&mut auth.password)
                        .id(field_id)
                        .password(!seen)
                        .desired_width(220.0),
                );
            });
            if asking
                && ui.input(|input| input.key_pressed(egui::Key::Enter))
                && !auth.password.is_empty()
            {
                submit = true;
            }
            ui.add_space(6.0);
            if auth.beside && auth.asked.is_none() {
                ui.label(egui::RichText::new("Checking…").color(palette.muted));
            } else if !auth.said.is_empty() || !auth.problem.is_empty() {
                // (What went wrong, and what the system says
                // meanwhile: a finger to be put on a reader.)
                ui.horizontal_wrapped(|ui| {
                    if !auth.problem.is_empty() {
                        ui.label(egui::RichText::new(&auth.problem).color(palette.error));
                    }
                    if !auth.said.is_empty() && auth.said != auth.problem {
                        ui.label(egui::RichText::new(&auth.said).color(palette.text));
                    }
                });
            } else if auth.checking {
                ui.label(egui::RichText::new("Checking…").color(palette.muted));
            } else {
                ui.label(
                    egui::RichText::new("Enter gives it · Esc refuses")
                        .size(12.0)
                        .color(palette.faint),
                );
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                if ui.button("Refuse").clicked() {
                    dismiss = true;
                }
            });
        });
    // A password while the first check waits for a finger: to a check
    // beside it, begun once the state is free again.
    let mut beside = None;
    if submit && auth.may_go_beside() {
        log::debug!("a password is given while the system's check waits for something else");
        auth.beside = true;
        auth.problem.clear();
        beside = Some((
            auth.ask.user.clone(),
            auth.ask.cookie.clone(),
            std::mem::take(&mut auth.password),
        ));
    } else if submit {
        // The answer goes to the system's check, which goes on.
        if let Some((_, _, answer)) = auth.asked.take() {
            auth.checking = true;
            auth.problem.clear();
            auth.said.clear();
            // (What was typed goes to the check alone, never to the log.)
            log::debug!("the authentication dialog's answer goes to the system's check");
            let _ = answer.send(Some(std::mem::take(&mut auth.password)));
        }
    }
    if dismiss {
        // (Taken back, whatever the system's check is at: it is told
        // at its next question, and its verdict is nobody's.)
        log::debug!("the authentication dialog is dismissed");
        if let Some((_, _, answer)) = auth.asked.take() {
            let _ = answer.send(None);
        }
        let _ = auth.ask.answer.send_blocking(false);
        state.auth = None;
        if let Some(shell) = &state.verdicts {
            shell.send(Message::NextRequest);
        }
        return Flow::Close;
    }
    if let Some((user, cookie, typed)) = beside {
        let sender = state.verdicts.clone();
        drop(state);
        auth_check(shared, user, cookie, Some(typed), sender);
    }
    Flow::Continue
}
