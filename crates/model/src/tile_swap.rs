//! Swapping two tiled windows by dragging one onto the other: with the key
//! held (Shift, until another is chosen), the tile under the pointer is
//! filled and the tiles of the layout are outlined while a tiled window is
//! dragged, and the two windows trade places when it is let go. Both stay
//! tiled. A drag without the key puts the window back in its own tile.
//!
//! (Until schema 29 there were snap zones here: rectangles of their own,
//! the same whatever the layout, into which a dropped window was taken out
//! of the layout and floated. What tile swapping uses of their settings is
//! kept, `crate::migrate`.)

use serde::{Deserialize, Serialize};

/// `desktop.tile_swap`.
#[derive(Debug, Clone, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct TileSwap {
    /// Whether a tiled window dropped on another tile trades places with
    /// the window there.
    pub enabled: bool,
    /// The key to hold while dragging (none: every drag of a tiled window
    /// onto another tile swaps the two). Shift by default, so that a window
    /// moved by accident goes back to its own tile.
    pub key: Option<DragKey>,
    /// Fill the tile the window would trade places with.
    pub show_preview: bool,
    /// Outline every tile of the layout while the key is held.
    pub outline_tiles: bool,
    /// How solid the filled tile is (0.0 to 1.0).
    pub preview_opacity: f32,
    /// The colour of the filled tile and the outlines (RGB).
    pub preview_color: (u8, u8, u8),
    /// Keys this version does not know: kept, and written back as they
    /// were, so a file from a newer gevrek survives being edited here.
    #[serde(flatten)]
    pub extra: crate::Extra,
}

impl Default for TileSwap {
    fn default() -> Self {
        Self {
            extra: Default::default(),
            enabled: true,
            key: Some(DragKey::Shift),
            show_preview: true,
            outline_tiles: true,
            preview_opacity: 0.3,
            preview_color: (0, 120, 215),
        }
    }
}

/// A key held while dragging.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, schemars::JsonSchema)]
pub enum DragKey {
    Shift,
    Control,
    Alt,
    Win,
}
