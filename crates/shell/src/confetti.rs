//! Confetti over a display, for a few seconds: the launcher's command for
//! a good day. The pointer goes through it.

use gevrek_shellkit::{Edge, Keyboard, Level, Place};

/// How long it falls, in seconds.
pub const LASTS: f32 = 4.0;

/// How many pieces there are.
const PIECES: u32 = 220;

/// One piece at a time: where it is, as parts of the display's width and
/// height, how it is turned, and which colour it has.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Piece {
    pub x: f32,
    pub y: f32,
    pub turned: f32,
    pub colour: usize,
    /// 1, and less as it goes.
    pub there: f32,
}

/// A number from 0 to 1 that belongs to a piece and a use.
fn chance(piece: u32, of: u32) -> f32 {
    let mut mixed = piece.wrapping_mul(0x9E37_79B9) ^ of.wrapping_mul(0x85EB_CA6B);
    mixed = (mixed ^ (mixed >> 15)).wrapping_mul(0x2C1B_3C6D);
    mixed = (mixed ^ (mixed >> 12)).wrapping_mul(0x297A_2D39);
    ((mixed ^ (mixed >> 15)) & 0xFFFF) as f32 / 65535.0
}

/// Every piece so many seconds after the beginning: thrown up from the two
/// lower corners, and falling.
pub fn pieces(at: f32) -> impl Iterator<Item = Piece> {
    (0..PIECES).filter_map(move |piece| {
        let of = |use_: u32| chance(piece, use_);
        let at = at - of(0) * 0.5;
        if at < 0.0 {
            return None;
        }
        let left = piece % 2 == 0;
        // (The air takes the speed it is thrown with.)
        let flown = 1.0 - (-2.2 * at).exp();
        let across = (0.05 + 0.6 * of(1)) * flown;
        let sway = 0.012 * (at * (2.0 + 3.0 * of(2)) + 6.0 * of(3)).sin();
        let x = if left { across } else { 1.0 - across };
        let y = 1.02 - (0.6 + 0.65 * of(4)) * flown + 0.11 * at * at;
        Some(Piece {
            x: x + sway,
            y,
            turned: at * (2.0 + 7.0 * of(5)) + 6.0 * of(6),
            colour: piece as usize,
            there: ((LASTS - 0.5 - at) / 0.6).clamp(0.0, 1.0),
        })
    })
}

pub fn place() -> Place {
    Place {
        name: "gevrek-confetti".to_string(),
        edge: Edge::Fill,
        level: Level::Marks,
        width: 0,
        height: 0,
        reserve: false,
        overhang: 0,
        keyboard: Keyboard::Never,
        margin: 0,
        output: None,
    }
}

/// Draw it. Says whether it goes on.
pub fn draw(ui: &egui::Ui, begun: std::time::Instant, accent: egui::Color32) -> bool {
    let at = begun.elapsed().as_secs_f32();
    if at > LASTS {
        return false;
    }
    let colours = [
        accent,
        egui::Color32::from_rgb(0xF9, 0x5D, 0x6A),
        egui::Color32::from_rgb(0xFF, 0xC6, 0x3D),
        egui::Color32::from_rgb(0x5B, 0x8D, 0xEF),
        egui::Color32::from_rgb(0xB0, 0x6B, 0xE8),
    ];
    let whole = ui.max_rect();
    for piece in pieces(at) {
        let middle = whole.min + egui::vec2(piece.x * whole.width(), piece.y * whole.height());
        // (It tumbles: seen from the side it is narrow.)
        let (sin, cos) = piece.turned.sin_cos();
        let wide = egui::vec2(cos, sin) * 5.5;
        let high = egui::vec2(-sin, cos) * 3.5 * (piece.turned * 1.7).cos();
        let corners = vec![
            middle + wide + high,
            middle + wide - high,
            middle - wide - high,
            middle - wide + high,
        ];
        let colour = colours[piece.colour % colours.len()].gamma_multiply(piece.there);
        ui.painter().add(egui::Shape::convex_polygon(
            corners,
            colour,
            egui::Stroke::NONE,
        ));
    }
    ui.ctx().request_repaint();
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_thrown_up_falls_and_is_gone() {
        let middle = |at: f32| {
            let all: Vec<f32> = pieces(at).map(|piece| piece.y).collect();
            all.iter().sum::<f32>() / all.len() as f32
        };
        assert!(middle(1.0) < middle(0.55));
        assert!(middle(3.5) > middle(1.5));
        assert!(pieces(1.0).any(|piece| piece.there == 1.0));
        assert!(pieces(LASTS).all(|piece| piece.there == 0.0));
        assert!(pieces(1.5).all(|piece| (-0.1..1.1).contains(&piece.x)));
    }
}
