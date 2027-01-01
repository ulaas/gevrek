//! A surface waits a moment for its pictures before it is shown.
//!
//! Programs' icons are found and read on other threads. A surface that did
//! not wait for them came up with letters in their places and had the icons
//! a frame or two later: seen as a flicker each time one opened. So the very
//! first frame asks for all of its pictures, and then waits for them
//! together, no longer than a person takes for at once. What is not there by
//! then comes in when it is found, as it always did; no later frame waits.

use std::time::{Duration, Instant};

/// How long all the pictures of a surface are waited for, together.
const MOMENT: Duration = Duration::from_millis(60);
/// How often it is looked whether one has come. (They come from several
/// places, by a channel or into a list: nothing common wakes this.)
const LOOK: Duration = Duration::from_millis(2);

/// What `look` finds, which is nothing until it has come. On a surface's
/// first frame it is waited for.
pub fn waited<T>(context: &egui::Context, mut look: impl FnMut() -> Option<T>) -> Option<T> {
    if let Some(found) = look() {
        return Some(found);
    }
    if context.cumulative_frame_nr() > 0 {
        return None;
    }
    // (Drawn twice, this frame: the first time only asks, so that the
    // pictures are looked for at the same time and not one by one.)
    if context.current_pass_index() == 0 {
        context.request_discard("pictures are on their way");
        return None;
    }
    let until = context.data_mut(|data| {
        *data.get_temp_mut_or_insert_with(
            egui::Id::unique("how long this surface waits for its pictures"),
            || Instant::now() + MOMENT,
        )
    });
    while Instant::now() < until {
        std::thread::sleep(LOOK);
        if let Some(found) = look() {
            return Some(found);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Draw one frame that wants three pictures, each there so long after
    /// it is asked for; how many it has in the end, and how long that took.
    fn frame(
        context: &egui::Context,
        asked: &mut [Option<Instant>; 3],
        after: Duration,
    ) -> (usize, Duration) {
        let began = Instant::now();
        let mut had = 0;
        let mut drawn = context.run_ui(egui::RawInput::default(), |ui| {
            had = asked
                .iter_mut()
                .filter_map(|asked| {
                    waited(ui.ctx(), || {
                        let asked = *asked.get_or_insert_with(Instant::now);
                        (asked.elapsed() >= after).then_some(())
                    })
                })
                .count();
        });
        drawn.textures_delta.clear();
        (had, began.elapsed())
    }

    #[test]
    fn the_first_frame_waits_for_its_pictures_together_and_no_later_one_does() {
        // Three that take 20 ms each are looked for at once: the frame has
        // all of them, well before one after the other would be there.
        let context = egui::Context::default();
        let after = Duration::from_millis(20);
        let (had, _) = frame(&context, &mut [None; 3], after);
        assert_eq!(had, 3);
        // Later, what is not there yet is not waited for.
        let (had, _) = frame(&context, &mut [None; 3], after);
        assert_eq!(had, 0);

        // What takes too long is not waited for without an end.
        let context = egui::Context::default();
        let (had, took) = frame(&context, &mut [None; 3], Duration::from_secs(600));
        assert_eq!(had, 0);
        assert!(took >= MOMENT && took < Duration::from_secs(60), "{took:?}");
    }
}
