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
        crate::polkit::FromAgent::Gone => {
            let mut shared = state.borrow_mut();
            shared.auth_waiting.clear();
            if let Some(auth) = shared.auth.take() {
                control.close(auth.surface);
            }
        }
    }
}

/// How wide the dialog is.
const WIDTH: u32 = 520;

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
        width: WIDTH,
        // (As tall as what it says, once that is laid out.)
        height: 236,
        reserve: false,
        overhang: 0,
        keyboard: Keyboard::Exclusive,
        margin: 0,
        output: None,
    };
    let drawn = Rc::clone(state);
    let mut fonts = false;
    let surface = control.open(place, move |ui, control| {
        draw_auth(&drawn, ui, &mut fonts, control)
    });
    let (user, cookie) = (ask.user.clone(), ask.cookie.clone());
    shared.auth = Some(Auth {
        surface,
        ask,
        checks: crate::polkit::Checks::default(),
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
    // (They end with the request.)
    let Some(helpers) = state
        .borrow()
        .auth
        .as_ref()
        .map(|auth| auth.checks.helpers())
    else {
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
                    crate::polkit::check(&user, &cookie, &helpers, ask, say)
                }
                None => crate::polkit::check(&user, &cookie, &helpers, ask, say),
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

/// What the dialog says.
struct Asked<'a> {
    message: &'a str,
    action: &'a str,
    /// What the system asks, in its words (its usual question for a
    /// password is said with whose it is).
    question: String,
    /// What is typed may be seen.
    seen: bool,
    /// Something can be typed now.
    asking: bool,
    /// No check runs: the last ended without a yes.
    idle: bool,
    checking: bool,
    said: &'a str,
    problem: &'a str,
}

/// What was done in the dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Done {
    Given,
    Refused,
    Again,
}

/// The dialog: what was done in it, and how tall it has to be.
fn auth_card(
    ui: &mut egui::Ui,
    palette: &theme::Palette,
    asked: Asked,
    password: &mut String,
) -> (Option<Done>, u32) {
    let mut done = None;
    if ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
        done = Some(Done::Refused);
    }
    let enter = ui.input(|input| input.key_pressed(egui::Key::Enter));
    let height = crate::dialog::card(ui, palette, |ui| {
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
        // (A program says what it asks for, in as many words as it likes:
        // the field and the buttons are there however many they are.)
        egui::ScrollArea::vertical()
            .max_height(220.0)
            .min_scrolled_height(220.0)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                let message = egui::RichText::new(asked.message).color(palette.text);
                ui.add(egui::Label::new(message).wrap());
                let action = egui::RichText::new(asked.action)
                    .size(11.5)
                    .monospace()
                    .color(palette.faint);
                ui.add(egui::Label::new(action).wrap());
            });
        ui.add_space(10.0);
        // (A question of some length has a line of its own.)
        ui.horizontal_wrapped(|ui| {
            ui.label(egui::RichText::new(&asked.question).color(palette.muted));
            let field_id = egui::Id::unique("gevrek authentication password");
            if asked.asking {
                ui.memory_mut(|memory| memory.request_focus(field_id));
            }
            ui.add_enabled(
                asked.asking,
                egui::TextEdit::singleline(password)
                    .id(field_id)
                    .password(!asked.seen)
                    .desired_width(220.0),
            );
        });
        if enter && asked.asking && !password.is_empty() {
            done = done.or(Some(Done::Given));
        }
        ui.add_space(6.0);
        // (What went wrong, and what the system says meanwhile: a finger
        // to be put on a reader.)
        if !asked.problem.is_empty() {
            ui.label(egui::RichText::new(asked.problem).color(palette.error));
        }
        if !asked.said.is_empty() && asked.said != asked.problem {
            ui.label(egui::RichText::new(asked.said).color(palette.text));
        }
        let hint = if asked.checking {
            "Checking\u{2026}"
        } else if asked.idle {
            "Enter tries again \u{b7} Esc refuses"
        } else {
            "Enter gives it \u{b7} Esc refuses"
        };
        ui.label(egui::RichText::new(hint).size(12.0).color(palette.muted));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
            if ui.button("Refuse").clicked() {
                done = Some(Done::Refused);
            }
            if asked.idle && (ui.button("Try again").clicked() || enter) {
                done = done.or(Some(Done::Again));
            }
        });
    });
    (done, height)
}

pub(super) fn draw_auth(
    shared: &Rc<RefCell<State>>,
    ui: &mut egui::Ui,
    fonts: &mut bool,
    control: &mut Control,
) -> Flow {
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
    let (question, seen) = match &auth.asked {
        Some((question, seen, _)) => (
            crate::polkit::question_shown(question, &auth.ask.user),
            *seen,
        ),
        None => (format!("Password of {}", auth.ask.user), false),
    };
    let idle = !auth.first && !auth.beside;
    let (done, height) = auth_card(
        ui,
        &palette,
        Asked {
            message: &auth.ask.message,
            action: &auth.ask.action,
            question,
            seen,
            // (While a finger is waited for a password may be typed
            // all the same.)
            asking: auth.asked.is_some() || auth.may_go_beside(),
            idle,
            checking: if auth.beside {
                auth.asked.is_none()
            } else {
                auth.checking && auth.said.is_empty() && auth.problem.is_empty()
            },
            said: &auth.said,
            problem: &auth.problem,
        },
        &mut auth.password,
    );
    control.resize(auth.surface, WIDTH, height);
    let submit = done == Some(Done::Given);
    // No check runs any more, and the request still waits: one more.
    if done == Some(Done::Again) {
        log::debug!("the system is asked to check once more");
        auth.first = true;
        auth.checking = true;
        auth.was_asked = false;
        auth.problem.clear();
        auth.said.clear();
        let (user, cookie) = (auth.ask.user.clone(), auth.ask.cookie.clone());
        let sender = state.verdicts.clone();
        drop(state);
        auth_check(shared, user, cookie, None, sender);
        return Flow::Continue;
    }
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
    if done == Some(Done::Refused) {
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

#[cfg(test)]
mod tests {
    use super::*;

    fn asked<'a>(message: &'a str, problem: &'a str) -> Asked<'a> {
        Asked {
            message,
            action: "org.rpm.dnf.v0.rpm.execute_transaction",
            question: "Password of ada".to_string(),
            seen: false,
            asking: true,
            idle: false,
            checking: false,
            said: "Place your finger on the fingerprint reader",
            problem,
        }
    }

    fn palette() -> theme::Palette {
        gevrek_ui::Settings::default().resolve(egui::Theme::Dark, egui::Color32::RED)
    }

    #[test]
    fn the_dialog_is_as_tall_as_what_it_says() {
        let palette = palette();
        let of = |message: &str, problem: &str| {
            crate::dialog::settled(WIDTH, |ui| {
                auth_card(ui, &palette, asked(message, problem), &mut String::new()).1
            })
        };
        let short = of("Authentication is needed.", "");
        let usual = of(
            "Authentication is required to install, remove or update packages on this system",
            "That was not right.",
        );
        let endless = of(
            &"Authentication is required to run a program. ".repeat(60),
            "",
        );
        for (before, after) in [short, usual, endless] {
            assert_eq!(before, after);
        }
        assert!(short.1 < usual.1 && usual.1 < endless.1);
        // (Below the limit of a card: the buttons are always there.)
        assert!(endless.1 < 600, "{}", endless.1);
    }

    #[test]
    fn a_password_is_given_and_a_check_that_ended_is_tried_again() {
        let palette = palette();
        let after = |idle: bool, typed: &str, key: egui::Key| {
            let context = egui::Context::default();
            let input = egui::RawInput {
                events: vec![egui::Event::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                ..Default::default()
            };
            let (mut done, mut typed) = (None, typed.to_string());
            let mut output = context.run_ui(input, |ui| {
                let asked = Asked {
                    idle,
                    asking: !idle,
                    ..asked("It is needed.", "")
                };
                done = done.or(auth_card(ui, &palette, asked, &mut typed).0);
            });
            output.textures_delta.clear();
            done
        };
        use egui::Key::{Enter, Escape};
        assert_eq!(after(false, "secret", Enter), Some(Done::Given));
        assert_eq!(after(false, "", Enter), None);
        assert_eq!(after(true, "", Enter), Some(Done::Again));
        assert_eq!(after(true, "", Escape), Some(Done::Refused));
    }

    /// Draw the dialog, to look at:
    ///
    ///     GEVREK_LOOK_OUT=auth.png cargo test -p gevrek-shell \
    ///         the_dialog_is_drawn_to_be_looked_at -- --ignored
    #[test]
    #[ignore = "draws a picture to look at: GEVREK_LOOK_OUT=<file>"]
    fn the_dialog_is_drawn_to_be_looked_at() {
        let out = std::env::var("GEVREK_LOOK_OUT").expect("GEVREK_LOOK_OUT: a file");
        let palette = palette();
        let message =
            "Authentication is required to install, remove or update packages on this system";
        let problem = "That was not right.";
        let (_, height) = crate::dialog::settled(WIDTH, |ui| {
            auth_card(ui, &palette, asked(message, problem), &mut String::new()).1
        });
        let mut painter = gevrek_ui::picture::Painter::sized((WIDTH, height)).unwrap();
        let context = egui::Context::default();
        let settings = gevrek_ui::Settings::default();
        theme::install_fonts(&context, false);
        theme::apply(&context, &palette, &settings);
        let (mut pixels, mut typed) = (Vec::new(), "secret".to_string());
        for step in 0..4 {
            pixels = painter.frame_of(&context, 10.0 + f64::from(step) * 0.4, Vec::new(), |ui| {
                auth_card(ui, &palette, asked(message, problem), &mut typed);
            });
        }
        painter.save(&pixels, std::path::Path::new(&out)).unwrap();
    }
}
