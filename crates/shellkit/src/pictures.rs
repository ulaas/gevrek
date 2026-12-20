//! The pictures a surface draws with, kept beside what draws them.
//!
//! egui says what a picture is once (and then only the parts of it that
//! change): the graphics device has it from then on, and nobody else.
//! When the device is gone (its driver was replaced, the card was taken
//! out), so are the pictures, and egui will not say them again. So each
//! one is kept here as it was last said, to be given to the device that
//! comes after. (A picture egui was handed is shared with it, not copied,
//! for as long as it is not changed in part.)

use std::collections::HashMap;
use std::sync::Arc;

use egui::epaint::{ImageData, ImageDelta};

#[derive(Default)]
pub(crate) struct Pictures {
    whole: HashMap<egui::TextureId, ImageDelta>,
}

impl Pictures {
    /// What egui said of a picture: all of it, or a part that changed.
    pub fn take_in(&mut self, id: egui::TextureId, said: &ImageDelta) {
        let Some([left, top]) = said.pos else {
            self.whole.insert(id, said.clone());
            return;
        };
        // (A part of a picture that was never said whole: nothing to put
        // it into.)
        let Some(kept) = self.whole.get_mut(&id) else {
            return;
        };
        kept.options = said.options;
        let (ImageData::Color(kept), ImageData::Color(part)) = (&mut kept.image, &said.image);
        let [width, height] = part.resolution();
        if left + width > kept.width() || top + height > kept.height() {
            return;
        }
        let kept = Arc::make_mut(kept);
        let across = kept.width();
        for row in 0..height {
            let to = (top + row) * across + left;
            let from = row * width;
            kept.pixels_mut()[to..to + width].copy_from_slice(&part.pixels()[from..from + width]);
        }
    }

    /// The picture is no longer drawn with.
    pub fn forget(&mut self, id: &egui::TextureId) {
        self.whole.remove(id);
    }

    /// Every picture that is drawn with now.
    pub fn ids(&self) -> impl Iterator<Item = egui::TextureId> + '_ {
        self.whole.keys().copied()
    }

    /// Every picture as it is now, said whole: for a device that has none
    /// of them.
    pub fn whole(&self) -> impl Iterator<Item = (egui::TextureId, &ImageDelta)> {
        self.whole.iter().map(|(id, picture)| (*id, picture))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Color32, ColorImage, TextureId, TextureOptions};

    fn said(size: [usize; 2], colour: Color32, pos: Option<[usize; 2]>) -> ImageDelta {
        ImageDelta {
            image: ImageData::Color(Arc::new(ColorImage::filled(size, colour))),
            options: TextureOptions::LINEAR,
            pos,
        }
    }

    fn pixels(pictures: &Pictures, id: TextureId) -> Vec<Color32> {
        let (_, picture) = pictures
            .whole()
            .find(|(kept, _)| *kept == id)
            .expect("kept");
        assert_eq!(picture.pos, None);
        let ImageData::Color(image) = &picture.image;
        image.pixels().to_vec()
    }

    #[test]
    fn a_part_that_changes_is_put_into_the_whole() {
        let id = TextureId::Managed(1);
        let mut pictures = Pictures::default();
        pictures.take_in(id, &said([3, 2], Color32::BLACK, None));
        pictures.take_in(id, &said([2, 1], Color32::WHITE, Some([1, 1])));
        let (b, w) = (Color32::BLACK, Color32::WHITE);
        assert_eq!(pixels(&pictures, id), vec![b, b, b, b, w, w]);
    }

    #[test]
    fn the_picture_egui_holds_is_not_changed_with_ours() {
        let id = TextureId::Managed(1);
        let mut pictures = Pictures::default();
        let first = said([2, 2], Color32::BLACK, None);
        pictures.take_in(id, &first);
        pictures.take_in(id, &said([1, 1], Color32::WHITE, Some([0, 0])));
        let ImageData::Color(theirs) = &first.image;
        assert!(theirs.pixels().iter().all(|pixel| *pixel == Color32::BLACK));
    }

    #[test]
    fn a_part_that_does_not_fit_or_has_no_whole_is_left_out() {
        let id = TextureId::Managed(1);
        let mut pictures = Pictures::default();
        pictures.take_in(id, &said([1, 1], Color32::WHITE, Some([0, 0])));
        assert_eq!(pictures.ids().count(), 0);
        pictures.take_in(id, &said([2, 2], Color32::BLACK, None));
        pictures.take_in(id, &said([2, 2], Color32::WHITE, Some([1, 1])));
        assert!(pixels(&pictures, id)
            .iter()
            .all(|pixel| *pixel == Color32::BLACK));
    }

    #[test]
    fn a_picture_said_again_whole_takes_the_place_of_the_old_one() {
        let id = TextureId::Managed(1);
        let mut pictures = Pictures::default();
        pictures.take_in(id, &said([2, 2], Color32::BLACK, None));
        pictures.take_in(id, &said([1, 1], Color32::WHITE, None));
        assert_eq!(pixels(&pictures, id), vec![Color32::WHITE]);
        pictures.forget(&id);
        assert_eq!(pictures.ids().count(), 0);
    }
}
