//! Swapping two tiled windows by dragging one onto the other
//! (`desktop.tile_swap`): while a tiled window is dragged with the key
//! held, the tile under the pointer is filled and every tile of the layout
//! is outlined; let go over another tile, the two windows trade places.
//! The tiles are the layout's own (`Container::rect`), laid out in the
//! room the panels leave, so what is shown is where the windows go.

use crate::container::Rect;
use crate::contract::SwapHints;
pub use gevrek_model::tile_swap::{DragKey, TileSwap};

/// The settings, the backend's way to read the key, and what the backend
/// was last asked to show.
pub struct TileSwapper {
    config: TileSwap,
    /// Asks the backend whether a key is held. Without one, a key the
    /// configuration names counts as not held.
    key_probe: fn(DragKey) -> bool,
    shown: SwapHints,
}

impl TileSwapper {
    pub fn new(config: TileSwap) -> Self {
        Self {
            config,
            key_probe: |_| false,
            shown: SwapHints::default(),
        }
    }

    /// Give the swapper the backend's way to read the keys held.
    pub fn with_key_probe(mut self, probe: fn(DragKey) -> bool) -> Self {
        self.key_probe = probe;
        self
    }

    pub fn set_config(&mut self, config: TileSwap) {
        self.config = config;
    }

    pub fn config(&self) -> &TileSwap {
        &self.config
    }

    /// Whether a drop now would swap: switched on, and its key held (or
    /// none asked for).
    pub fn is_armed(&self) -> bool {
        self.config.enabled && self.config.key.is_none_or(|key| (self.key_probe)(key))
    }

    /// What is to be shown for a window dragged over `tiles` (the layout's
    /// tiles of its workspace), `target` being the one it would trade
    /// places with: that one filled, every tile outlined, each as the
    /// configuration asks. Nothing while a drop would not swap.
    pub fn hints(&self, tiles: &[Rect], target: Option<Rect>) -> SwapHints {
        use gevrek_model::geometry::Rect as Told;
        let told = |rect: &Rect| Told {
            x: rect.x,
            y: rect.y,
            width: rect.width,
            height: rect.height,
        };
        let mut hints = SwapHints::default();
        if !self.is_armed() {
            return hints;
        }
        if self.config.show_preview {
            hints.target = target.as_ref().map(told);
        }
        if self.config.outline_tiles {
            hints.outlines = tiles.iter().map(told).collect();
        }
        if hints.is_empty() {
            return hints;
        }
        hints.colour = self.config.preview_color;
        hints.alpha = (self.config.preview_opacity.clamp(0.0, 1.0) * 255.0).round() as u8;
        hints
    }

    /// Take `hints` as what is shown from now on. `false` where that is
    /// what is shown already: the backend is asked only for a change.
    pub fn show_hints(&mut self, hints: &SwapHints) -> bool {
        if self.shown == *hints {
            return false;
        }
        self.shown = hints.clone();
        true
    }
}

impl Default for TileSwapper {
    fn default() -> Self {
        Self::new(TileSwap::default())
    }
}

/// The tile `point` lies in, of `tiles` (each with what it is known by),
/// other than `own`: the window there is the one a window dragged from
/// `own` trades places with. None over its own tile, or over none.
pub fn tile_under<T: Copy + PartialEq>(
    tiles: &[(T, Rect)],
    point: (i32, i32),
    own: T,
) -> Option<T> {
    tiles
        .iter()
        .find(|(_, rect)| {
            point.0 >= rect.x
                && point.0 < rect.x + rect.width
                && point.1 >= rect.y
                && point.1 < rect.y + rect.height
        })
        .map(|(tile, _)| *tile)
        .filter(|tile| *tile != own)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn armed() -> TileSwapper {
        TileSwapper::new(TileSwap {
            key: None,
            ..TileSwap::default()
        })
    }

    #[test]
    fn the_tile_under_the_pointer_is_the_one_to_trade_with_but_not_its_own() {
        let tiles = [
            (0, Rect::new(0, 0, 960, 1080)),
            (1, Rect::new(960, 0, 960, 540)),
            (2, Rect::new(960, 540, 960, 540)),
        ];
        assert_eq!(tile_under(&tiles, (1200, 800), 0), Some(2));
        assert_eq!(tile_under(&tiles, (1200, 100), 0), Some(1));
        assert_eq!(tile_under(&tiles, (100, 100), 0), None, "its own");
        assert_eq!(tile_under(&tiles, (3000, 100), 0), None, "no tile there");
        // (The edge between two belongs to the second.)
        assert_eq!(tile_under(&tiles, (960, 540), 0), Some(2));
    }

    #[test]
    fn what_is_shown_is_what_the_configuration_asks_and_only_with_the_key() {
        let tiles = [Rect::new(0, 0, 960, 1080), Rect::new(960, 0, 960, 1080)];
        let hints = armed().hints(&tiles, Some(tiles[1]));
        assert_eq!(hints.outlines.len(), 2);
        assert_eq!(hints.target.map(|rect| rect.x), Some(960));
        assert_eq!((hints.colour, hints.alpha), ((0, 120, 215), 77));

        let mut swapper = armed();
        swapper.set_config(TileSwap {
            key: None,
            outline_tiles: false,
            ..TileSwap::default()
        });
        let hints = swapper.hints(&tiles, None);
        assert!(hints.is_empty(), "no tile to fill, none outlined");

        // Its key is not held (nothing answers here): nothing.
        let keyed = TileSwapper::new(TileSwap::default());
        assert!(!keyed.is_armed());
        assert!(keyed.hints(&tiles, Some(tiles[1])).is_empty());
        let held =
            TileSwapper::new(TileSwap::default()).with_key_probe(|key| key == DragKey::Shift);
        assert!(held.is_armed());
        // Switched off: nothing, key or not.
        let off = TileSwapper::new(TileSwap {
            enabled: false,
            key: None,
            ..TileSwap::default()
        });
        assert!(!off.is_armed());
    }

    #[test]
    fn the_backend_is_asked_only_for_a_change() {
        let mut swapper = armed();
        let tiles = [Rect::new(0, 0, 960, 1080)];
        let hints = swapper.hints(&tiles, None);
        assert!(swapper.show_hints(&hints));
        assert!(!swapper.show_hints(&hints));
        assert!(swapper.show_hints(&SwapHints::default()));
    }
}
