//! The tiles as they are shown while a tiled window is dragged with the
//! key of tile swapping held: the tile whose window it would trade places
//! with, filled, and the edges of every tile of its workspace
//! (`desktop.tile_swap`: `show_preview`, `outline_tiles`, `preview_color`,
//! `preview_opacity`).
//!
//! Two windows of gevrek's own, made when they are first needed and
//! hidden, not destroyed, in between: one as large as the tile that is
//! filled, and one over all the tiles whose shape is their edges alone.
//! Each is one colour, seen through as much as it is told to be; clicks go
//! through both, and neither ever has the keyboard. They lie over every
//! window, the dragged one too (it is seen through them). Their class
//! begins with `Gevrek_Border`, as all of gevrek's own windows that are
//! not to be managed.

use gevrek_engine::contract::SwapHints;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const CLASS: windows::core::PCWSTR = windows::core::w!("Gevrek_BorderTiles");

/// How thick a tile's edges are drawn, and how solid, of 255.
const EDGE: i32 = 3;
const EDGE_ALPHA: u8 = 217;

/// A rectangle: its left, its top, how wide, how high.
type Piece = (i32, i32, i32, i32);

#[derive(Default)]
pub struct SwapMarks {
    fill: Option<HWND>,
    edges: Option<HWND>,
    class_registered: bool,
}

/// A copy of the window manager's state does not own the windows made
/// here.
impl Clone for SwapMarks {
    fn clone(&self) -> Self {
        Self::default()
    }
}

/// The room all the tiles take together: the edges' window is that large.
/// `None` where there is no tile with a size.
pub fn room_of(tiles: &[Piece]) -> Option<Piece> {
    let sized = || tiles.iter().filter(|tile| tile.2 > 0 && tile.3 > 0);
    let left = sized().map(|tile| tile.0).min()?;
    let top = sized().map(|tile| tile.1).min()?;
    let right = sized().map(|tile| tile.0 + tile.2).max()?;
    let bottom = sized().map(|tile| tile.1 + tile.3).max()?;
    Some((left, top, right - left, bottom - top))
}

/// The four edges of a tile, each a rectangle, inside the tile (two tiles
/// side by side show two lines, each its own), in the points of the room
/// whose corner is `corner`.
pub fn edges_of(tile: Piece, corner: (i32, i32)) -> [Piece; 4] {
    let (x, y, w, h) = (tile.0 - corner.0, tile.1 - corner.1, tile.2, tile.3);
    let line = EDGE.min(w / 2).min(h / 2).max(0);
    [
        (x, y, w, line),
        (x, y + h - line, w, line),
        (x, y + line, line, h - 2 * line),
        (x + w - line, y + line, line, h - 2 * line),
    ]
}

/// # Safety
/// Called by Windows alone, on the thread that made the window, with the
/// window and what belongs to the message. What a window here keeps is its
/// colour, a number.
unsafe extern "system" fn window_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        // One colour, kept in the window's user data.
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            if !hdc.is_invalid() {
                let mut rect = RECT::default();
                let _ = GetClientRect(hwnd, &mut rect);
                let brush = CreateSolidBrush(COLORREF(GetWindowLongW(hwnd, GWLP_USERDATA) as u32));
                FillRect(hdc, &rect, brush);
                let _ = DeleteObject(brush.into());
                let _ = EndPaint(hwnd, &ps);
            }
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        // (Only gevrek takes these away.)
        WM_CLOSE => LRESULT(0),
        // Never take the mouse or the focus.
        WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

impl SwapMarks {
    /// Show what `hints` says, and nothing where it says nothing.
    pub fn show(&mut self, hints: &SwapHints) {
        let colour =
            (hints.colour.2 as u32) << 16 | (hints.colour.1 as u32) << 8 | hints.colour.0 as u32;
        let target = hints
            .target
            .map(|tile| (tile.x, tile.y, tile.width, tile.height))
            .filter(|tile| tile.2 > 0 && tile.3 > 0 && hints.alpha > 0);
        let tiles: Vec<Piece> = hints
            .outlines
            .iter()
            .map(|tile| (tile.x, tile.y, tile.width, tile.height))
            .collect();
        let room = room_of(&tiles);
        if target.is_some() || room.is_some() {
            self.register_class();
        }
        // The edges first: the filled tile lies under them.
        match room {
            Some(room) => {
                let Some(hwnd) = Self::window(&mut self.edges) else {
                    return;
                };
                // SAFETY: a window of this thread's own (`edges`); what it
                // keeps is a colour. The regions made here are let go of
                // once they are joined into the one the window takes,
                // which is the window's then or let go of (`give_region`).
                unsafe {
                    let shape = CreateRectRgn(0, 0, 0, 0);
                    for tile in tiles.iter().filter(|tile| tile.2 > 0 && tile.3 > 0) {
                        for (x, y, w, h) in edges_of(*tile, (room.0, room.1)) {
                            if w <= 0 || h <= 0 {
                                continue;
                            }
                            let edge = CreateRectRgn(x, y, x + w, y + h);
                            let _ = CombineRgn(Some(shape), Some(shape), Some(edge), RGN_OR);
                            let _ = DeleteObject(edge.into());
                        }
                    }
                    Self::place(hwnd, room, colour, EDGE_ALPHA);
                    let _ = super::window_manager::give_region(hwnd, shape);
                }
            }
            None => Self::hide(self.edges),
        }
        match target {
            Some(tile) => {
                let Some(hwnd) = Self::window(&mut self.fill) else {
                    return;
                };
                // SAFETY: a window of this thread's own (`fill`).
                unsafe { Self::place(hwnd, tile, colour, hints.alpha) };
            }
            None => Self::hide(self.fill),
        }
    }

    fn register_class(&mut self) {
        if self.class_registered {
            return;
        }
        // SAFETY: a plain class with this module's procedure; its name is
        // a constant.
        unsafe {
            let wc = WNDCLASSW {
                lpfnWndProc: Some(window_proc),
                lpszClassName: CLASS,
                ..Default::default()
            };
            let _ = RegisterClassW(&wc);
        }
        self.class_registered = true;
    }

    /// The window kept in `slot`, made where there is none (or where the
    /// one there was is gone). `None` where the system makes none.
    fn window(slot: &mut Option<HWND>) -> Option<HWND> {
        // SAFETY: a plain question.
        if slot.is_some_and(|hwnd| !unsafe { IsWindow(Some(hwnd)).as_bool() }) {
            *slot = None;
        }
        if slot.is_none() {
            // SAFETY: a window of this thread's own from here on, kept in
            // `slot`; it is never shown before it is placed.
            let made = unsafe {
                CreateWindowExW(
                    WS_EX_LAYERED
                        | WS_EX_TRANSPARENT
                        | WS_EX_NOACTIVATE
                        | WS_EX_TOOLWINDOW
                        | WS_EX_TOPMOST,
                    CLASS,
                    windows::core::w!(""),
                    WS_POPUP,
                    0,
                    0,
                    1,
                    1,
                    None,
                    None,
                    Some(HINSTANCE(std::ptr::null_mut())),
                    None,
                )
            };
            match made {
                Ok(hwnd) if !hwnd.is_invalid() => *slot = Some(hwnd),
                Ok(_) => {}
                Err(error) => log::debug!("no window to show the snap tiles on: {error}"),
            }
        }
        *slot
    }

    /// Put a window where it belongs, in its colour, over every other
    /// window, without giving it the keyboard.
    ///
    /// # Safety
    /// `hwnd` is a window of this thread's own, made by `window`.
    unsafe fn place(hwnd: HWND, at: Piece, colour: u32, alpha: u8) {
        if GetWindowLongW(hwnd, GWLP_USERDATA) as u32 != colour {
            SetWindowLongW(hwnd, GWLP_USERDATA, colour as i32);
            let _ = InvalidateRect(Some(hwnd), None, true);
        }
        let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), alpha, LWA_ALPHA);
        let _ = SetWindowPos(
            hwnd,
            Some(HWND_TOPMOST),
            at.0,
            at.1,
            at.2,
            at.3,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
    }

    fn hide(window: Option<HWND>) {
        if let Some(hwnd) = window {
            // SAFETY: a window of this thread's own; one that is gone
            // already is not hidden, and nothing is said.
            unsafe {
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_edges_window_is_as_large_as_all_the_zones_together() {
        let tiles = [(1920, 0, 1280, 1440), (3200, 0, 1280, 720), (0, 0, 0, 50)];
        assert_eq!(room_of(&tiles), Some((1920, 0, 2560, 1440)));
        assert_eq!(room_of(&[]), None);
        assert_eq!(room_of(&[(5, 5, 0, 0)]), None);
    }

    #[test]
    fn the_edges_of_a_zone_lie_inside_it_in_the_rooms_own_points() {
        let edges = edges_of((2020, 50, 400, 300), (1920, 0));
        assert_eq!(
            edges,
            [
                (100, 50, 400, 3),
                (100, 347, 400, 3),
                (100, 53, 3, 294),
                (497, 53, 3, 294)
            ]
        );
        // One too small for its edges has none that reach outside it.
        for (_, _, w, h) in edges_of((0, 0, 4, 1), (0, 0)) {
            assert!((0..=4).contains(&w) && (0..=1).contains(&h));
        }
    }
}
