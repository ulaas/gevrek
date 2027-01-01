//! The pictures of the programs.

use super::*;

/// What a window's picture is looked for by. The picture its program
/// gave the window itself comes first. Else the program's own: on Linux
/// by what the program calls itself (the name its icon has in the icon
/// theme), on Windows by its file (whose icon the system draws: the
/// window manager names the whole path there as the window's own
/// picture, and the name alone is only what is left without it).
pub fn task_icon(own: &str, app_id: &str, class: &str, exe: &str) -> String {
    if !own.is_empty() {
        return own.to_string();
    }
    if cfg!(target_os = "windows") {
        return exe.to_string();
    }
    let _ = exe;
    if app_id.is_empty() { class } else { app_id }.to_string()
}

/// How a window's picture stands with the taskbar.
#[derive(Clone)]
pub(super) enum TaskPicture {
    /// It is being looked for (off the drawing thread).
    Looking,
    None,
    Found(std::sync::Arc<gevrek_system::icons::Picture>),
}

/// The colour a program's picture is drawn with: in the panel's one
/// colour for them where it has one (`icon_tint`), times what it would be.
pub(super) fn tinted(ink: &Ink, colour: egui::Color32) -> egui::Color32 {
    match ink.tint {
        Some(tint) => tint * colour,
        None => colour,
    }
}

/// A picture's pixels (RGBA) grey, light where they were light, as
/// see-through as they were: drawn with a colour, the picture in that
/// colour alone.
pub fn greyed(pixels: &[u8]) -> Vec<u8> {
    pixels
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|pixel| {
            let light = 0.299 * f32::from(pixel[0])
                + 0.587 * f32::from(pixel[1])
                + 0.114 * f32::from(pixel[2]);
            // (Never darker than a third: a dark part stays to be seen.)
            let grey = (85.0 + light * 170.0 / 255.0).round().clamp(0.0, 255.0) as u8;
            [grey, grey, grey, pixel[3]]
        })
        .collect()
}

/// The pictures of windows, by what they were looked for by: found once
/// for the whole program, on a thread of their own.
pub(super) fn task_pictures(
) -> &'static std::sync::Mutex<std::collections::HashMap<String, TaskPicture>> {
    static PICTURES: std::sync::OnceLock<
        std::sync::Mutex<std::collections::HashMap<String, TaskPicture>>,
    > = std::sync::OnceLock::new();
    PICTURES.get_or_init(Default::default)
}

/// The side a window's picture is looked for at, in pixels: enough for a
/// panel on a display scaled to twice its size.
pub(super) const TASK_PICTURE: u32 = 40;

/// The picture of a window for its button in the taskbar, when there is
/// one and it was found; while it is looked for the button has its words
/// alone, and is drawn again a moment later.
pub(super) fn task_picture(
    context: &egui::Context,
    name: &str,
    grey: bool,
) -> Option<egui::TextureHandle> {
    if name.is_empty() {
        return None;
    }
    let now = || {
        let mut known = task_pictures()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        match known.get(name) {
            Some(state) => state.clone(),
            None => {
                known.insert(name.to_string(), TaskPicture::Looking);
                let wanted = name.to_string();
                let spawned = std::thread::Builder::new()
                    .name("gevrek-task-icon".to_string())
                    .spawn(move || {
                        let found = look_for_picture(&wanted);
                        // (Said when asked to: the desktop check reads it.)
                        log::debug!(
                            "the taskbar's picture for {wanted:?} was found={}",
                            found.is_some()
                        );
                        task_pictures()
                            .lock()
                            .unwrap_or_else(|poisoned| poisoned.into_inner())
                            .insert(
                                wanted,
                                found.map_or(TaskPicture::None, |picture| {
                                    TaskPicture::Found(std::sync::Arc::new(picture))
                                }),
                            );
                    });
                if spawned.is_err() {
                    known.insert(name.to_string(), TaskPicture::None);
                }
                TaskPicture::Looking
            }
        }
    };
    let state = crate::patience::waited(context, || {
        let state = now();
        (!matches!(state, TaskPicture::Looking)).then_some(state)
    })
    .unwrap_or(TaskPicture::Looking);
    match state {
        TaskPicture::None => None,
        TaskPicture::Looking => {
            context.request_repaint_after(std::time::Duration::from_millis(150));
            None
        }
        TaskPicture::Found(picture) => {
            let id = egui::Id::unique(("task-picture", name, grey));
            let kept: Option<egui::TextureHandle> = context.data(|data| data.get_temp(id));
            Some(kept.unwrap_or_else(|| {
                // (Grey, to be drawn in one colour.)
                let pixels = if grey {
                    greyed(&picture.pixels)
                } else {
                    picture.pixels.clone()
                };
                let image = egui::ColorImage::from_rgba_unmultiplied(
                    [picture.width as usize, picture.height as usize],
                    &pixels,
                );
                let texture = context.load_texture(
                    format!("task-{name}{}", if grey { "-grey" } else { "" }),
                    image,
                    egui::TextureOptions::LINEAR,
                );
                context.data_mut(|data| data.insert_temp(id, texture.clone()));
                texture
            }))
        }
    }
}

/// Look for a picture by its name, or read it from the file that is named.
pub(super) fn look_for_picture(name: &str) -> Option<gevrek_system::icons::Picture> {
    #[cfg(target_os = "linux")]
    {
        if name.starts_with('/') {
            return gevrek_system::icons::load(std::path::Path::new(name), TASK_PICTURE);
        }
        // (By the program's name, or by its application's entry.)
        gevrek_system::icons::picture_of_app(name, TASK_PICTURE)
    }
    #[cfg(not(target_os = "linux"))]
    gevrek_system::icons::picture(name, TASK_PICTURE)
}

/// What stands on a window's button in the taskbar: its title, cut where
/// it is long; its program's name where it has no title.
pub fn task_label(task: &Task) -> String {
    const LETTERS: usize = 24;
    let words = if task.title.trim().is_empty() {
        task.class.trim()
    } else {
        task.title.trim()
    };
    if words.chars().count() <= LETTERS {
        words.to_string()
    } else {
        let start: String = words.chars().take(LETTERS - 1).collect();
        format!("{}…", start.trim_end())
    }
}
