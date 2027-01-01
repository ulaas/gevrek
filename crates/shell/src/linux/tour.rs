//! The tutorial.

use super::*;

/// Begin the tutorial (the lesson to take next), or nothing when it is
/// taken already: its card comes up at the bottom of the display, over
/// everything, and never has the keyboard.
/// The ring of the tutorial as the shell holds it.
pub(super) struct Ring {
    pub(super) surface: SurfaceId,
    /// The display's name, as its surface was opened on it.
    pub(super) output: Option<String>,
    /// Where the ring is, in the display's own points.
    pub(super) at: Rc<std::cell::Cell<crate::tutoring::Around>>,
}

/// The display the tutorial is on, as the window manager's state
/// tells of it: the name a surface is opened on it by, and where its
/// corner is on the desktop (windows are told of by their places on
/// the desktop; a surface draws in its display's own points).
pub(super) fn ring_display(
    wm: Option<&serde_json::Value>,
    display: &str,
) -> (Option<String>, (i32, i32)) {
    let monitors = wm.and_then(|wm| wm["monitors"].as_array());
    let Some(monitor) = monitors.and_then(|monitors| {
        monitors
            .iter()
            .find(|monitor| monitor["name"].as_str() == Some(display))
            .or_else(|| {
                monitors
                    .iter()
                    .find(|monitor| monitor["is_focused"].as_bool() == Some(true))
            })
            .or(monitors.first())
    }) else {
        return (None, (0, 0));
    };
    let name = monitor["connector"]
        .as_str()
        .filter(|name| !name.is_empty())
        .or_else(|| monitor["name"].as_str())
        .filter(|name| !name.is_empty())
        .map(str::to_string);
    let number = |value: &serde_json::Value| value.as_f64().unwrap_or(0.0).round() as i32;
    (
        name,
        (
            number(&monitor["position"]["x"]),
            number(&monitor["position"]["y"]),
        ),
    )
}

/// The ring is around `around` (a place on the desktop; none: there
/// is no ring). It is drawn on one surface over the whole of the
/// tutorial's display, above everything, which the pointer goes
/// through: opened where there was none, drawn again where the ring
/// is around something else, closed where there is nothing to be
/// around. (Windows has four thin surfaces for it, its sides: there a
/// surface as large as a display is not seen through everywhere.)
pub(super) fn put_ring(
    ring: &mut Option<Ring>,
    around: Option<crate::tutoring::Around>,
    (output, corner): (Option<String>, (i32, i32)),
    accent: egui::Color32,
    control: &mut Control,
) {
    // (On another display than before: its surface is of that one.)
    if ring
        .as_ref()
        .is_some_and(|ring| around.is_none() || ring.output != output)
    {
        if let Some(ring) = ring.take() {
            if control.is_open(ring.surface) {
                control.close(ring.surface);
            }
        }
    }
    let Some((x, y, width, height)) = around else {
        return;
    };
    let around = (x - corner.0, y - corner.1, width, height);
    match ring.as_ref() {
        Some(ring) => {
            if ring.at.get() != around {
                ring.at.set(around);
                control.redraw(ring.surface);
            }
        }
        None => {
            let place = Place {
                name: "gevrek-ring".to_string(),
                edge: Edge::Fill,
                level: Level::Marks,
                width: 0,
                height: 0,
                reserve: false,
                overhang: 0,
                keyboard: Keyboard::Never,
                margin: 0,
                output: output.clone(),
            };
            let at = Rc::new(std::cell::Cell::new(around));
            let drawn = Rc::clone(&at);
            let surface = control.open(place, move |ui, _| {
                use crate::tutoring::{RING, RING_GAP};
                let (x, y, width, height) = drawn.get();
                // As far outside what it is around as on Windows, and
                // as thick: the line's middle is half of it further.
                let rect = egui::Rect::from_min_size(
                    egui::pos2(x as f32, y as f32),
                    egui::vec2(width as f32, height as f32),
                )
                .expand(RING_GAP as f32 + RING as f32 / 2.0);
                ui.painter().rect_stroke(
                    rect,
                    0.0,
                    egui::Stroke::new(RING as f32, accent),
                    egui::StrokeKind::Middle,
                );
                Flow::Continue
            });
            *ring = Some(Ring {
                surface,
                output,
                at,
            });
        }
    }
}

pub(super) fn tutorial_start(
    state: &Rc<RefCell<State>>,
    lesson: Option<&str>,
    control: &mut Control,
) {
    if state.borrow().tutorial.is_some() {
        let mut state = state.borrow_mut();
        let todo = match (&mut state.tutorial, lesson) {
            (Some((_, tutoring, _)), Some(lesson)) => tutoring.take_instead(lesson, Instant::now()),
            _ => Vec::new(),
        };
        let state = &mut *state;
        crate::tutoring::carry_out(&mut state.tutorial, &state.link, todo);
        return;
    }
    let now = Instant::now();
    let begun = crate::tutoring::Tutoring::begin(
        lesson,
        gevrek_tutorial::progress::file(),
        &state.borrow().facts,
        now,
    );
    let Some((tutoring, todo)) = begun else {
        log::warn!("the tutorial has no lesson to take");
        return;
    };
    log::info!(
        "the tutorial begins with the lesson {}",
        tutoring.lesson().id
    );
    let place = Place {
        name: "gevrek-coach".to_string(),
        edge: Edge::Bottom,
        level: Level::Overlay,
        width: crate::coach::SIZE.0,
        height: crate::coach::SIZE.1,
        reserve: false,
        overhang: 0,
        keyboard: Keyboard::Never,
        margin: crate::tutoring::CARD_MARGIN as i32,
        output: None,
    };
    let shared = Rc::clone(state);
    let mut fonts = false;
    let id = control.open(place, move |ui, control| {
        use crate::tutoring::Shown;
        let context = ui.ctx().clone();
        let mut state = shared.borrow_mut();
        let state = &mut *state;
        if !fonts {
            theme::install_fonts_for(&context, &state.settings, gevrek_ui::fonts::Area::Dialogs);
            fonts = true;
        }
        let palette = state.settings.resolve(egui::Theme::Dark, state.accent);
        theme::apply(&context, &palette, &state.settings);
        let now = Instant::now();
        // The desktop as it stands, with the shell's own surfaces that
        // are up (they come and go without a word from the window
        // manager).
        let mut facts = state.facts.clone();
        if state.launcher.is_some() {
            facts.surfaces.push("gevrek-launcher".to_string());
        }
        if state.control_centre.is_some() {
            facts.surfaces.push("gevrek-control-centre".to_string());
        }
        if state.centre.is_some() {
            facts
                .surfaces
                .push("gevrek-notification-centre".to_string());
        }
        if state.power.is_some() {
            facts.surfaces.push("gevrek-power".to_string());
        }
        let still = state.settings.reduce_motion;
        let accent = state.accent;
        let display = ring_display(state.wm.as_ref(), &facts.display);
        let Some((_, tutoring, _)) = state.tutorial.as_mut() else {
            put_ring(&mut state.ring, None, display, accent, control);
            return Flow::Close;
        };
        let mut todo = tutoring.facts(facts.clone(), now);
        todo.extend(tutoring.tick(now));
        // The ring around what the step that waits is about: the
        // window with the keyboard, or all the windows. (The panel
        // rings itself: where it is on the display is its surface's own
        // to know here.)
        let around = crate::tutoring::ring_around(tutoring.spot(), &facts, None);
        put_ring(&mut state.ring, around, display.clone(), accent, control);
        // One of the shell's own surfaces draws its ring itself.
        let ringed = crate::tutoring::ringed(tutoring.spot(), true);
        if std::mem::replace(&mut state.ringed, ringed) != ringed {
            let (launcher, control_centre, centre, power) = (
                state.launcher.as_ref().map(|(id, _)| *id),
                state.control_centre.as_ref().map(|(id, ..)| *id),
                state.centre.as_ref().map(|(id, _)| *id),
                state.power.as_ref().map(|(id, ..)| *id),
            );
            for id in [launcher, control_centre, centre, power]
                .into_iter()
                .flatten()
            {
                control.redraw(id);
            }
            for id in state.panels.values() {
                control.redraw(*id);
            }
        }
        let pressed = match tutoring.shown(now) {
            Shown::Setting(lesson) => crate::coach::draw_setting(ui, &palette, lesson),
            Shown::Step {
                lesson,
                at,
                step,
                state: step_state,
                help,
                paused,
                only_shown,
            } => {
                let keys = match (step.act, state.running.as_ref()) {
                    (gevrek_tutorial::lessons::Act::Command(command), Some((config, _))) => {
                        gevrek_tutorial::keys_for(config, command)
                    }
                    _ => Vec::new(),
                };
                crate::coach::draw(
                    ui,
                    &palette,
                    &crate::coach::View {
                        lesson,
                        at,
                        step,
                        keys,
                        state: step_state,
                        help,
                        paused,
                        still,
                        only_shown,
                    },
                )
            }
            Shown::Between { done, next, count } => {
                crate::coach::draw_between(ui, &palette, done, next, count)
            }
        };
        for input in pressed {
            todo.extend(tutoring.pressed(input, now));
        }
        crate::tutoring::carry_out(&mut state.tutorial, &state.link, todo);
        if state.tutorial.is_none() {
            put_ring(&mut state.ring, None, display, accent, control);
            return Flow::Close;
        }
        // (Looked at again a few times a second: a step is done, help
        // comes, by time and by what the window manager says.)
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(200));
        Flow::Continue
    });
    let mut state = state.borrow_mut();
    let state = &mut *state;
    state.tutorial = Some((id, tutoring, Vec::new()));
    crate::tutoring::carry_out(&mut state.tutorial, &state.link, todo);
}
