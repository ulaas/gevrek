//! The zones on the desktop.

use super::*;

/// The running configuration is another: the zones of the desktop
/// are started, told, or put away, as it says
/// (`desktop.zones.enabled`).
pub(super) fn zones_configured(state: &Rc<RefCell<State>>, control: &mut Control) {
    let mut shared = state.borrow_mut();
    let shared = &mut *shared;
    let Some(config) = shared
        .running
        .as_ref()
        .map(|(config, _)| config.desktop.zones.clone())
    else {
        return;
    };
    let Some(sender) = shared.verdicts.clone() else {
        return;
    };
    let look = Rc::clone(state);
    crate::zones::surfaces::Running::configured(
        &mut shared.zones,
        &config,
        control,
        move || {
            sender.send(Message::Zones);
        },
        move || {
            Rc::new(move |ui: &egui::Ui, fonts: &mut bool| {
                let state = look.borrow();
                let context = ui.ctx();
                if !*fonts {
                    theme::install_fonts_for(
                        context,
                        &state.settings,
                        gevrek_ui::fonts::Area::Zones,
                    );
                    *fonts = true;
                }
                let palette = state.settings.resolve(egui::Theme::Dark, state.accent);
                theme::apply(context, &palette, &state.settings);
                (palette, state.settings.clone())
            })
        },
        // What an item opens is started by the window manager, as
        // what the launcher starts is: no child of the shell.
        || {
            let tell = shared.link.teller();
            crate::zones::Starter {
                dispatch: Box::new(move |command| tell(Request::Dispatch(command))),
                terminal: shared.terminal.clone(),
            }
        },
        // (Nothing draws desktop icons here but the zones.)
        false,
    );
}

/// The zones asked to be looked at. What they changed of the
/// configuration (a zone made, renamed, rolled up) is written as the
/// shell writes any change of its own.
pub(super) fn zones_woken(state: &Rc<RefCell<State>>, control: &mut Control) {
    let changed = {
        let state = state.borrow();
        let Some(zones) = &state.zones else {
            return;
        };
        let changed = zones.woken(control);
        zones.publish(&state.link);
        changed
    };
    let Some(changed) = changed else {
        return;
    };
    let mut state = state.borrow_mut();
    if let Some((mut config, _)) = state.running.clone() {
        config.desktop.zones = changed;
        apply_configuration(&mut state, config);
    }
}
