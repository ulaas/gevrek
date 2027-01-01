//! Pictures and films of the screen.

use super::*;

/// Write a picture to a file and say where it is.
pub(super) fn keep(
    state: &Rc<RefCell<State>>,
    picture: &crate::screenshot::Picture,
    control: &mut Control,
) {
    // On the clipboard too, to be pasted at once (where the clipboard
    // is kept by the shell).
    let wanted = state.borrow().screenshots.clone();
    let copied = wanted.clipboard
        && match (&state.borrow().clipboard, crate::screenshot::png(picture)) {
            (Some(clipboard), Ok(png)) => {
                clipboard.put_picture(png);
                true
            }
            _ => false,
        };
    // Only for pasting, where the configuration says so (and the
    // clipboard took it: a picture is never lost for that).
    if !wanted.save && copied {
        return tell(
            state,
            "Screenshot copied",
            "It is on the clipboard.",
            control,
        );
    }
    let folder = crate::screenshot::folder_of(&wanted.folder);
    match crate::screenshot::save(picture, &folder) {
        Ok(path) => tell(
            state,
            if copied {
                "Screenshot saved and copied"
            } else {
                "Screenshot saved"
            },
            &path.display().to_string(),
            control,
        ),
        Err(error) => tell(
            state,
            "The screenshot was not saved",
            &format!("{error:#}"),
            control,
        ),
    }
}

/// The recording's key: begin a film of the display with the
/// keyboard (or, with `window`, of the place the window with the
/// keyboard has now), or end the one that is going on and say where
/// it is.
pub(super) fn toggle_recording(state: &Rc<RefCell<State>>, window: bool, control: &mut Control) {
    let going = state.borrow_mut().recording.take();
    if let Some(recording) = going {
        log::debug!("the recording ends: asked again");
        for id in state.borrow().panels.values() {
            control.redraw(*id);
        }
        // The file is finished beside the shell: it waits for nothing.
        if let Some(sender) = state.borrow().verdicts.clone() {
            if let Err(error) = std::thread::Builder::new()
                .name("gevrek-record-end".to_string())
                .spawn(move || {
                    sender.send(Message::Recorded(recording.finish()));
                })
            {
                log::warn!("the recording is not finished: no thread for it: {error}");
            }
        }
        return show_osd(state, Osd::words(icons::STOP, "Recording ended"), control);
    }
    let (output, ..) = focused_place(&state.borrow());
    let (of, words) = if window {
        // The window by its own pictures: it is followed wherever
        // it is moved to.
        let Some((title, app_id)) = state.borrow().wm.as_ref().and_then(focused_window) else {
            return tell(
                state,
                "No recording",
                "No window has the keyboard to be recorded.",
                control,
            );
        };
        (
            crate::record::Of::Window { title, app_id },
            "Recording the window: the same key ends it",
        )
    } else {
        (
            crate::record::Of::Display { output, part: None },
            "Recording the screen: the same key ends it",
        )
    };
    begin_recording(state, of, words, control);
}

/// The title and the program of the window that has the keyboard.
pub(super) fn focused_window(wm: &serde_json::Value) -> Option<(String, String)> {
    window_in_use(wm).map(|window| {
        let said = |key: &str| window[key].as_str().unwrap_or_default().to_string();
        (said("title"), said("app_id"))
    })
}

pub(super) fn window_in_use(wm: &serde_json::Value) -> Option<&serde_json::Value> {
    wm["monitors"]
        .as_array()?
        .iter()
        .flat_map(|monitor| monitor["workspace"]["detailed_windows"].as_array())
        .flatten()
        .find(|window| window["is_focused"].as_bool().unwrap_or(false))
}

/// The same window, as its program is asked of it.
pub(super) fn told_window(wm: &serde_json::Value) -> Option<gevrek_launch::tools::Window> {
    let window = window_in_use(wm)?;
    Some(gevrek_launch::tools::Window {
        id: window["window_id"].as_u64()?,
        process: window["pid"].as_u64().unwrap_or_default() as u32,
        title: window["title"].as_str().unwrap_or_default().to_string(),
    })
}

/// Begin a film of something, and say so.
pub(super) fn begin_recording(
    state: &Rc<RefCell<State>>,
    of: crate::record::Of,
    words: &str,
    control: &mut Control,
) {
    let (folder, sound) = {
        let state = state.borrow();
        (
            crate::screenshot::folder_of(&state.screenshots.folder),
            state.screenshots.record_sound,
        )
    };
    match crate::record::start(of, &folder, sound) {
        Ok(recording) => {
            // (Asked for and not to be had: said, and the film is
            // taken without it.)
            let silent = sound && !recording.sound;
            {
                let mut state = state.borrow_mut();
                state.recording = Some(recording);
                // (Its mark comes on the panels.)
                for id in state.panels.values() {
                    control.redraw(*id);
                }
            }
            if silent {
                tell(
                    state,
                    "Recording without sound",
                    "GStreamer cannot listen to the sound server here (its pulsesrc is missing).",
                    control,
                );
            }
            show_osd(state, Osd::words(icons::RECORD, words), control);
        }
        Err(error) => tell(state, "No recording", &format!("{error:#}"), control),
    }
}

/// A screenshot key: the display, the focused window, or a part
/// chosen by dragging.
pub(super) fn screenshot(state: &Rc<RefCell<State>>, which: &str, control: &mut Control) {
    let (output, window, logical) = focused_place(&state.borrow());
    log::debug!(
        "a screenshot ({which}) of {}",
        output.as_deref().unwrap_or("the display")
    );
    let picture = match crate::screenshot::take(output.as_deref()) {
        Ok(picture) => picture,
        Err(error) => {
            log::debug!("no picture of the screen: {error:#}");
            return tell(
                state,
                "No picture of the screen",
                &format!("{error:#}"),
                control,
            );
        }
    };
    // The picture is in the display's own pixels; places are logical.
    let scale = logical
        .filter(|size| size.0 > 0.0)
        .map_or(1.0, |size| picture.width as f32 / size.0);
    match which {
        "screenshot_window" => {
            let part = window.and_then(|(x, y, width, height)| {
                let device = |value: f32| (value * scale).round().max(0.0) as u32;
                crate::screenshot::crop(
                    &picture,
                    (device(x), device(y), device(width), device(height)),
                )
            });
            match part {
                Some(part) => keep(state, &part, control),
                None => tell(
                    state,
                    "No window has the keyboard",
                    "The whole display was not taken instead.",
                    control,
                ),
            }
        }
        "screenshot_region" => {
            if state.borrow().region.is_some() {
                return;
            }
            state.borrow_mut().region_output = output.clone();
            let place = Place {
                name: "gevrek-screenshot".to_string(),
                edge: Edge::Fill,
                level: Level::Overlay,
                width: 0,
                height: 0,
                reserve: false,
                overhang: 0,
                keyboard: Keyboard::Exclusive,
                margin: 0,
                output,
            };
            let picture = Rc::new(picture);
            let shared = Rc::clone(state);
            let mut texture: Option<egui::TextureHandle> = None;
            let id = control.open(place, move |ui, control| {
                draw_region(&shared, ui, control, &mut texture)
            });
            state.borrow_mut().region = Some((id, picture, None));
        }
        _ => keep(state, &picture, control),
    }
}

/// Write a picture an application asked for through the portal to
/// a file of gevrek's own (under the cache), for the portal to hand
/// on. `None` where it could not be written.
pub(super) fn hand_over(picture: &crate::screenshot::Picture) -> Option<std::path::PathBuf> {
    let folder = gevrek_model::paths::cache_dir().join("portal");
    match crate::screenshot::save(picture, &folder) {
        Ok(file) => Some(file),
        Err(error) => {
            log::warn!("the picture an application asked for was not written: {error:#}");
            None
        }
    }
}

/// An application asks (through the portal) for a picture of the
/// screen: the display that has the keyboard at once, or what the
/// user chooses of it.
pub(super) fn picture_asked(
    state: &Rc<RefCell<State>>,
    ask: crate::portal::PictureAsk,
    control: &mut Control,
) {
    if !ask.interactive {
        let (output, ..) = focused_place(&state.borrow());
        let file = match crate::screenshot::take(output.as_deref()) {
            Ok(picture) => hand_over(&picture),
            Err(error) => {
                log::warn!("no picture of the screen for an application: {error:#}");
                None
            }
        };
        log::debug!(
            "an application asked for a picture of the screen: {}",
            if file.is_some() { "given" } else { "none" }
        );
        let _ = ask.answer.send_blocking(file);
        return;
    }
    choose_for(state, RegionFor::Picture(ask.answer), control);
}

/// The frozen picture of the display is put up for this purpose;
/// where it cannot be (one is up already, no picture is to be had)
/// whoever asked is told that nothing was chosen.
pub(super) fn choose_for(state: &Rc<RefCell<State>>, purpose: RegionFor, control: &mut Control) {
    let refuse = |purpose: RegionFor| match purpose {
        RegionFor::Picture(answer) => {
            log::debug!("an application's picture of the screen is refused: one is chosen already, or none can be had");
            let _ = answer.send_blocking(None);
        }
        RegionFor::Colour(answer) => {
            log::debug!("an application's colour is refused: a part is chosen already, or no picture can be had");
            let _ = answer.send_blocking(None);
        }
        _ => {}
    };
    if state.borrow().region.is_some() {
        return refuse(purpose);
    }
    state.borrow_mut().region_for = purpose;
    screenshot(state, "screenshot_region", control);
    if state.borrow().region.is_none() {
        let purpose = std::mem::take(&mut state.borrow_mut().region_for);
        refuse(purpose);
    }
}

/// The frozen picture of the display, to drag a part out of.
pub(super) fn draw_region(
    shared: &Rc<RefCell<State>>,
    ui: &mut egui::Ui,
    control: &mut Control,
    texture: &mut Option<egui::TextureHandle>,
) -> Flow {
    let context = ui.ctx().clone();
    let (picture, began, accent) = {
        let state = shared.borrow();
        let Some((_, picture, began)) = &state.region else {
            return Flow::Close;
        };
        (Rc::clone(picture), *began, state.accent)
    };
    let shown = texture.get_or_insert_with(|| {
        let image = egui::ColorImage::from_rgba_unmultiplied(
            [picture.width as usize, picture.height as usize],
            &picture.pixels,
        );
        context.load_texture("gevrek screenshot", image, egui::TextureOptions::LINEAR)
    });
    let screen = ui.max_rect();
    let whole = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
    let painter = ui.painter();
    let for_colour = matches!(shared.borrow().region_for, RegionFor::Colour(_));
    // (A colour is picked from the picture as it is, not dimmed.)
    let light = if for_colour { 255 } else { 110 };
    painter.image(shown.id(), screen, whole, egui::Color32::from_gray(light));
    context.set_cursor_icon(egui::CursorIcon::Crosshair);
    // The picture's pixel under a place on the surface.
    let pixel_at = |at: egui::Pos2| -> Option<[u8; 3]> {
        let x = ((at.x / screen.width()) * picture.width as f32) as i64;
        let y = ((at.y / screen.height()) * picture.height as f32) as i64;
        if x < 0 || y < 0 || x >= i64::from(picture.width) || y >= i64::from(picture.height) {
            return None;
        }
        let index = (y as usize * picture.width as usize + x as usize) * 4;
        picture
            .pixels
            .get(index..index + 3)
            .map(|pixel| [pixel[0], pixel[1], pixel[2]])
    };
    let response = ui.interact(screen, ui.scope_id().with("region"), egui::Sense::drag());
    let pointer = response.interact_pointer_pos();
    if response.drag_started() {
        if let (Some(at), Some(region)) = (pointer, shared.borrow_mut().region.as_mut()) {
            region.2 = Some(at);
        }
    }
    let chosen = began
        .zip(pointer.or_else(|| context.pointer_latest_pos()))
        .map(|(from, to)| egui::Rect::from_two_pos(from, to))
        .filter(|_| !for_colour);
    if for_colour {
        // The colour under the pointer, shown beside it.
        if let Some((at, [red, green, blue])) = context
            .pointer_latest_pos()
            .and_then(|at| pixel_at(at).map(|pixel| (at, pixel)))
        {
            let swatch =
                egui::Rect::from_min_size(at + egui::vec2(18.0, 18.0), egui::vec2(44.0, 44.0));
            painter.rect_filled(swatch, 6.0, egui::Color32::from_rgb(red, green, blue));
            painter.rect_stroke(
                swatch,
                6.0,
                egui::Stroke::new(2.0, egui::Color32::WHITE),
                egui::StrokeKind::Outside,
            );
        }
        painter.text(
            screen.center_top() + egui::vec2(0.0, 40.0),
            egui::Align2::CENTER_CENTER,
            "Press on the colour to take · Esc leaves",
            egui::FontId::proportional(16.0),
            egui::Color32::WHITE,
        );
    } else if let Some(part) = chosen {
        // The chosen part at its full light, with an edge.
        let uv = egui::Rect::from_min_max(
            egui::pos2(part.min.x / screen.width(), part.min.y / screen.height()),
            egui::pos2(part.max.x / screen.width(), part.max.y / screen.height()),
        );
        painter.image(shown.id(), part, uv, egui::Color32::WHITE);
        painter.rect_stroke(
            part,
            0.0,
            egui::Stroke::new(1.5, accent),
            egui::StrokeKind::Outside,
        );
    } else {
        painter.text(
            screen.center_top() + egui::vec2(0.0, 40.0),
            egui::Align2::CENTER_CENTER,
            match shared.borrow().region_for {
                RegionFor::Film => "Drag over the part to record · Esc leaves",
                RegionFor::Picture(_) => {
                    "Drag over the part to hand over, or press for all of it · Esc leaves"
                }
                _ => "Drag over the part to keep · Esc leaves",
            },
            egui::FontId::proportional(16.0),
            egui::Color32::WHITE,
        );
    }
    let mut done =
        context.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
    let mut taken = None;
    let mut pixels = None;
    // Let go where it was pressed: no part, but a place.
    let mut pressed_at = None;
    // (A press let go at once may never have been a drag to the
    // toolkit: the button going up ends it all the same.)
    let let_go = response.drag_stopped() || context.input(|input| input.pointer.primary_released());
    if let_go {
        if chosen.is_none_or(|part| part.width() < 3.0 && part.height() < 3.0) {
            pressed_at = pointer.or_else(|| context.pointer_latest_pos());
        }
        if let Some(part) = chosen.filter(|part| part.width() >= 3.0 && part.height() >= 3.0) {
            let across = picture.width as f32 / screen.width();
            let down = picture.height as f32 / screen.height();
            let part = (
                (part.min.x * across).round().max(0.0) as u32,
                (part.min.y * down).round().max(0.0) as u32,
                (part.width() * across).round() as u32,
                (part.height() * down).round() as u32,
            );
            pixels = Some(part);
            taken = crate::screenshot::crop(&picture, part);
        }
        done = true;
    }
    if done {
        let (purpose, output) = {
            let mut state = shared.borrow_mut();
            state.region = None;
            (
                std::mem::take(&mut state.region_for),
                state.region_output.take(),
            )
        };
        match (purpose, pixels, taken) {
            // Chosen to be filmed: from now on, that part.
            (RegionFor::Film, Some(part), _) => begin_recording(
                shared,
                crate::record::Of::Display {
                    output,
                    part: Some(part),
                },
                "Recording the part: the same key ends it",
                control,
            ),
            (RegionFor::Keep, _, Some(part)) => keep(shared, &part, control),
            // For an application: the part, or all of the display
            // where it was only pressed on; nothing where it was left.
            (RegionFor::Picture(answer), _, taken) => {
                let wanted = taken.or_else(|| {
                    pressed_at.map(|_| crate::screenshot::Picture {
                        width: picture.width,
                        height: picture.height,
                        pixels: picture.pixels.clone(),
                    })
                });
                let file = wanted.and_then(|picture| hand_over(&picture));
                log::debug!(
                    "an application's picture of the screen: {}",
                    if file.is_some() {
                        "given"
                    } else {
                        "left by the person"
                    }
                );
                let _ = answer.send_blocking(file);
            }
            (RegionFor::Colour(answer), _, _) => {
                let colour = pressed_at.and_then(pixel_at).map(|[red, green, blue]| {
                    (
                        f64::from(red) / 255.0,
                        f64::from(green) / 255.0,
                        f64::from(blue) / 255.0,
                    )
                });
                log::debug!(
                    "an application's colour: {}",
                    if colour.is_some() {
                        "picked"
                    } else {
                        "left by the person"
                    }
                );
                let _ = answer.send_blocking(colour);
            }
            _ => {}
        }
        return Flow::Close;
    }
    Flow::Continue
}
