//! Programs pinned to the panel, and the keys of its buttons.

use super::*;

/// Say something of the shell's own as a notification.
/// Something asked of the pinned programs (the `pins` command, a
/// line of a taskbar button's menu): done, what is to be started
/// started, and what cannot be said.
pub(super) fn pins_asked(
    shared: &Rc<RefCell<State>>,
    fields: &[(String, String)],
    control: &mut Control,
) {
    let Some(action) = crate::pins::asked_of(fields) else {
        return;
    };
    use gevrek_model::command::PinsAction;
    match &action {
        // The `index`-th button of the taskbar of the display in use.
        PinsAction::Activate { index, another, .. } => {
            let list = action.list().to_string();
            let activation = {
                let state = shared.borrow();
                let numbers = state.numbers.borrow();
                numbers.of(&list).and_then(|(panel, numbered)| {
                    crate::panel::activated(numbered, *index, *another)
                        .map(|activation| (activation, panel.to_string()))
                })
            };
            match activation {
                Some((crate::panel::Activation::Go(window), _)) => {
                    shared
                        .borrow()
                        .link
                        .send(Request::Dispatch(crate::panel::go_to_window(window)));
                }
                Some((crate::panel::Activation::Start(program), panel)) => {
                    let start = shared
                        .borrow()
                        .pins
                        .borrow_mut()
                        .with_installed(|board, apps| board.start_of(&list, &program, apps));
                    match start {
                        Some(start) => {
                            let output = crate::panel::key_display(&panel).to_string();
                            start_pinned(&shared.borrow(), start, Some(&output));
                            for id in shared.borrow().panels.values() {
                                control.redraw(*id);
                            }
                        }
                        None => log::info!("pins: {program:?} starts nothing"),
                    }
                }
                None => log::debug!("pins: the taskbar has no button {index} to go to"),
            }
        }
        // The keyboard to the taskbar.
        PinsAction::Keyboard { .. } => {
            let list = action.list().to_string();
            let panel = shared.borrow().numbers.borrow().keyboard_panel(&list);
            let Some(panel) = panel else {
                log::info!("pins: no taskbar shows the list {list:?} to give the keyboard to");
                return;
            };
            let mut state = shared.borrow_mut();
            if let Some(before) = state.panel_keys.take() {
                if let Some(id) = state.panels.get(&before) {
                    control.set_keyboard(*id, Keyboard::Never);
                }
            }
            if let Some(id) = state.panels.get(&panel).copied() {
                control.set_keyboard(id, Keyboard::Exclusive);
                state.panel_keys = Some(panel);
            }
            for id in state.panels.values() {
                control.redraw(*id);
            }
        }
        _ => act_on_pins(shared, &action, control),
    }
}

/// Whether the taskbars show their buttons' numbers: the keys that go
/// to them by their numbers are held.
pub(super) fn numbers_shown(state: &State) -> bool {
    state.running.as_ref().is_some_and(|(config, _)| {
        crate::pins::number_keys(&config.desktop.bindings).contains(&state.held)
    })
}

/// The taskbar that has the keyboard gives it back.
pub(super) fn leave_taskbar_keys(shared: &Rc<RefCell<State>>, control: &mut Control) {
    let mut state = shared.borrow_mut();
    if let Some(panel) = state.panel_keys.take() {
        if let Some(id) = state.panels.get(&panel) {
            control.set_keyboard(*id, Keyboard::Never);
        }
        for id in state.panels.values() {
            control.redraw(*id);
        }
    }
}

/// Do what is asked of the pins: the panels drawn again where they
/// changed, why not where they did not, a program started.
pub(super) fn act_on_pins(
    shared: &Rc<RefCell<State>>,
    action: &gevrek_model::command::PinsAction,
    control: &mut Control,
) {
    let acted = {
        let state = shared.borrow();
        let acted = state
            .pins
            .borrow_mut()
            .with_installed(|board, apps| board.act(action, state.wm.as_ref(), apps));
        acted
    };
    let mut refused = None;
    let start = crate::pins::after(
        acted,
        |why| refused = Some(why),
        || {
            for id in shared.borrow().panels.values() {
                control.redraw(*id);
            }
        },
    );
    if let Some(why) = refused {
        show_osd(shared, Osd::words(icons::PUSH_PIN, &why), control);
    }
    if let Some(start) = start {
        start_pinned(&shared.borrow(), start, None);
    }
}

/// Start what a pinned program starts, as the launcher starts it: an
/// installed program over the bus where it wants that, else by its
/// command, which the window manager runs (its window on `output`
/// where one is said); a file, a folder or an address with what
/// opens it. An installed program is counted as the launcher counts
/// it.
pub(super) fn start_pinned(state: &State, start: crate::pins::Start, output: Option<&str>) {
    use crate::pins::Start;
    let exec = |program: &str, args: &[String]| serde_json::json!({"command": "exec", "program": program, "args": args});
    match start {
        Start::App(app) => {
            if let Some(output) = output {
                let expect = serde_json::json!({"command": "expect_window", "output": output});
                state.link.send(Request::Dispatch(expect.to_string()));
            }
            let command = crate::launcher::start_command(&app, &state.terminal);
            if app.dbus_activatable {
                let tell = state.link.teller();
                let activation = crate::launcher::Activation {
                    app: app.id.clone(),
                    action: None,
                };
                crate::activate::start(activation, move || {
                    if !command.is_null() {
                        tell(Request::Dispatch(command.to_string()));
                    }
                });
            } else if !command.is_null() {
                state.link.send(Request::Dispatch(command.to_string()));
            }
            let path = crate::launcher::usage_file();
            crate::launcher::Usage::load(&path).bump(&app.id, &path);
            log::info!("pins: {} is started", app.name);
        }
        Start::Command { exec: words, cwd } => {
            let Some((program, args)) = words.split_first() else {
                return;
            };
            if let Some(cwd) = cwd {
                log::debug!("pins: {program} is started where gevrek runs, not in {cwd}");
            }
            state
                .link
                .send(Request::Dispatch(exec(program, args).to_string()));
        }
        Start::Open(place) => state
            .link
            .send(Request::Dispatch(exec("xdg-open", &[place]).to_string())),
    }
}
