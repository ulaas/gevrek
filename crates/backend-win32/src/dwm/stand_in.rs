//! A window that comes in is seen coming in as a picture of itself.
//!
//! On Windows a window can only be moved and sized for real
//! (`SetWindowPos`): a window that grows into its place is sized anew at
//! every frame, and its program has to lay it out and draw it again at
//! every size. A program that has only just started cannot keep up, and
//! one that draws with DirectComposition (Chromium and Electron, the
//! newer Windows programs) shows nothing at all at a size it has not drawn
//! yet: the window flickered in and out all the way in.
//!
//! So the window is put in its place at once, at its size, unseen (alpha
//! 0), and a stand-in shows it coming: a window of gevrek's that holds a
//! DWM thumbnail of it, a live picture the compositor scales itself. Only
//! the picture moves; the program draws its window once, where it stays.
//! When the movement is over the window is seen again and the stand-in
//! goes, a frame later, so that the two are never both missing.
//!
//! A window that is laid out anew at another size goes there as a picture
//! too, but not one that is made larger or smaller: writing that is
//! squeezed and let go again is seen. Its picture is as large as the
//! window, and more or less of it is shown (`Fit::Cut`): one that grows
//! has its new size from the start and is uncovered, one that shrinks is
//! covered, and has its new size when it is there (`hold_for`). Its
//! program lays it out once a side, not once a frame.
//!
//! The stand-in spans every display and is not seen anywhere but where
//! the picture is (it has no surface of its own), nor felt: clicks go
//! through it. Its class begins with `Gevrek_Border`, as all of gevrek's
//! own windows that are not to be managed.

use crate::dwm::container::Rect;
use crate::dwm::WindowHandle;
use std::collections::HashMap;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const CLASS: windows::core::PCWSTR = windows::core::w!("Gevrek_BorderStandIn");

/// How a picture fills a place that is not as large as its window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Fit {
    /// Made larger or smaller.
    Scaled,
    /// As large as it is, from its top left corner on.
    Cut,
}

struct StandIn {
    fit: Fit,
    /// Where the window itself is to go when it is seen again, if it is
    /// not there yet.
    settles: Option<Rect>,
    hwnd: HWND,
    thumbnail: isize,
    /// Where the stand-in's own top left corner is on the screen.
    origin: (i32, i32),
    /// Where the picture was last put (what is seen of the window).
    rect: Rect,
    /// How solid the window is to be when it is seen again.
    alpha: u8,
    /// Nothing of the picture is seen outside this.
    within: Option<Rect>,
}

impl StandIn {
    fn destroy(&self) {
        // SAFETY: the thumbnail and window are this program's own.
        unsafe {
            let _ = DwmUnregisterThumbnail(self.thumbnail);
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

#[derive(Default)]
pub struct StandIns {
    class_registered: bool,
    live: HashMap<WindowHandle, StandIn>,
    /// Stand-ins whose windows are seen again, to be destroyed at the
    /// next frame: by then the window has been drawn where it is.
    retired: Vec<StandIn>,
}

/// A copy of the window manager's state does not own the windows made
/// here (as with `aura::Auras`): it has no stand-ins.
impl Clone for StandIns {
    fn clone(&self) -> Self {
        Self::default()
    }
}

impl StandIns {
    fn register_class(&mut self) {
        if self.class_registered {
            return;
        }
        /// # Safety
        /// Called by Windows alone, on the thread that made the window, with
        /// the window and what belongs to the message.
        unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
            DefWindowProcW(hwnd, msg, wp, lp)
        }
        let class = WNDCLASSW {
            lpfnWndProc: Some(proc),
            lpszClassName: CLASS,
            ..Default::default()
        };
        // SAFETY: a plain class with a plain procedure.
        unsafe {
            let _ = RegisterClassW(&class);
        }
        self.class_registered = true;
    }

    /// Show a picture of `source` at `rect` (what is seen of a window, on
    /// the screen), right above `source`. `part` is what is seen of the
    /// window in its own coordinates (the window without its invisible
    /// frame). `false` where no picture can be had: the window is then
    /// left to move itself.
    pub fn open(
        &mut self,
        handle: WindowHandle,
        source: HWND,
        alpha: u8,
        rect: Rect,
        part: RECT,
    ) -> bool {
        self.close_at_once(handle);
        self.register_class();
        // SAFETY: plain calls; `source` may be gone, which they survive.
        unsafe {
            let source_ex = GetWindowLongW(source, GWL_EXSTYLE);
            let topmost = source_ex & WS_EX_TOPMOST.0 as i32 != 0;
            let mut ex = WS_EX_NOREDIRECTIONBITMAP
                | WS_EX_LAYERED
                | WS_EX_TRANSPARENT
                | WS_EX_TOOLWINDOW
                | WS_EX_NOACTIVATE;
            if topmost {
                ex |= WS_EX_TOPMOST;
            }
            let origin = (
                GetSystemMetrics(SM_XVIRTUALSCREEN),
                GetSystemMetrics(SM_YVIRTUALSCREEN),
            );
            let Ok(hwnd) = CreateWindowExW(
                ex,
                CLASS,
                windows::core::w!(""),
                WS_POPUP,
                origin.0,
                origin.1,
                GetSystemMetrics(SM_CXVIRTUALSCREEN).max(1),
                GetSystemMetrics(SM_CYVIRTUALSCREEN).max(1),
                None,
                None,
                Some(HINSTANCE(std::ptr::null_mut())),
                None,
            ) else {
                return false;
            };
            let thumbnail = match DwmRegisterThumbnail(hwnd, source) {
                Ok(thumbnail) => thumbnail,
                Err(error) => {
                    log::debug!(
                        "No picture of window {:?} to stand in for it: {error}",
                        handle
                    );
                    let _ = DestroyWindow(hwnd);
                    return false;
                }
            };
            let stand_in = StandIn {
                fit: Fit::Scaled,
                settles: None,
                hwnd,
                thumbnail,
                origin,
                rect,
                alpha,
                within: None,
            };
            if !show_picture(&stand_in, rect, part) {
                stand_in.destroy();
                return false;
            }
            // Right above the window: what is above it stays above it.
            // (The window right above it may be the lowest of the windows
            // that stay on top, when it is the highest of the others: the
            // stand-in then is the highest of the others.)
            let above = GetWindow(source, GW_HWNDPREV).unwrap_or_default();
            let above_is_topmost = !above.is_invalid()
                && GetWindowLongW(above, GWL_EXSTYLE) & WS_EX_TOPMOST.0 as i32 != 0;
            let after = if above.is_invalid() || (above_is_topmost && !topmost) {
                if topmost {
                    HWND_TOPMOST
                } else {
                    HWND_TOP
                }
            } else {
                above
            };
            let _ = SetWindowPos(
                hwnd,
                Some(after),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
            self.live.insert(handle, stand_in);
        }
        true
    }

    pub fn has(&self, handle: WindowHandle) -> bool {
        self.live.contains_key(&handle)
    }

    /// Where the picture of `handle` is.
    pub fn rect(&self, handle: WindowHandle) -> Option<Rect> {
        self.live.get(&handle).map(|stand_in| stand_in.rect)
    }

    /// From now on the picture of `handle` is cut and not made smaller,
    /// and the window goes to `settles` when it is seen again.
    pub fn cut_until(&mut self, handle: WindowHandle, settles: Rect) {
        if let Some(stand_in) = self.live.get_mut(&handle) {
            stand_in.fit = Fit::Cut;
            stand_in.settles = Some(settles);
        }
    }

    /// Nothing of the picture of `handle` is seen outside `within` from
    /// its next move on.
    pub fn keep_within(&mut self, handle: WindowHandle, within: Rect) {
        if let Some(stand_in) = self.live.get_mut(&handle) {
            stand_in.within = Some(within);
        }
    }

    /// Whether the picture of `handle` is one that is cut.
    pub fn is_cut(&self, handle: WindowHandle) -> bool {
        self.live
            .get(&handle)
            .is_some_and(|stand_in| stand_in.fit == Fit::Cut)
    }

    /// Where `handle` belongs, if it is only there when it is seen again.
    pub fn settles(&self, handle: WindowHandle) -> Option<Rect> {
        self.live.get(&handle)?.settles
    }

    pub fn handles(&self) -> Vec<WindowHandle> {
        self.live.keys().copied().collect()
    }

    /// Stand-ins that are shown or still to be destroyed: the loop goes
    /// on at the pace of a frame while there are any.
    pub fn count(&self) -> usize {
        self.live.len() + self.retired.len()
    }

    /// The picture of `handle` over every window that does not stay on
    /// top (over what an overview has put behind the pictures).
    pub fn raise(&self, handle: WindowHandle) {
        if let Some(stand_in) = self.live.get(&handle) {
            // SAFETY: the window is this program's own.
            unsafe {
                let _ = SetWindowPos(
                    stand_in.hwnd,
                    Some(HWND_TOP),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
            }
        }
    }

    /// Put the picture of `handle` at `rect`.
    pub fn place(&mut self, handle: WindowHandle, rect: Rect, part: RECT) {
        if let Some(stand_in) = self.live.get_mut(&handle) {
            stand_in.rect = rect;
            show_picture(stand_in, rect, part);
        }
    }

    /// The strength `handle` is to have once it is seen again; the picture
    /// is as strong meanwhile. `false` when it has no stand-in.
    pub fn set_alpha(&mut self, handle: WindowHandle, alpha: u8, part: RECT) -> bool {
        let Some(stand_in) = self.live.get_mut(&handle) else {
            return false;
        };
        stand_in.alpha = alpha;
        let rect = stand_in.rect;
        show_picture(stand_in, rect, part);
        true
    }

    /// The window stands for itself again: its stand-in is put away
    /// (destroyed at the next `sweep`). The strength it is to have.
    pub fn take(&mut self, handle: WindowHandle) -> Option<u8> {
        let stand_in = self.live.remove(&handle)?;
        let alpha = stand_in.alpha;
        self.retired.push(stand_in);
        Some(alpha)
    }

    /// Destroy the stand-ins put away before.
    pub fn sweep(&mut self) {
        for stand_in in self.retired.drain(..) {
            stand_in.destroy();
        }
    }

    fn close_at_once(&mut self, handle: WindowHandle) {
        if let Some(stand_in) = self.live.remove(&handle) {
            stand_in.destroy();
        }
    }
}

impl Drop for StandIns {
    fn drop(&mut self) {
        self.sweep();
        for (_, stand_in) in self.live.drain() {
            stand_in.destroy();
        }
    }
}

/// Where a window is, unseen, while its picture goes from `start` to
/// `target`: along each side as long as the longer of the two, and there
/// where that one is (so never beyond what the two cover together).
pub fn hold_for(start: Rect, target: Rect) -> Rect {
    let along = |from: (i32, i32), to: (i32, i32)| if to.1 >= from.1 { to } else { from };
    let (x, width) = along((start.x, start.width), (target.x, target.width));
    let (y, height) = along((start.y, start.height), (target.y, target.height));
    Rect::new(x, y, width, height)
}

/// As much of `part` as a place of this size shows. (A place larger than
/// the window, a spring's overshoot or a program that will not grow, shows
/// all of it: made larger rather than with a gap.)
fn cut(part: RECT, (width, height): (i32, i32)) -> RECT {
    RECT {
        right: part.right.min(part.left + width.max(1)),
        bottom: part.bottom.min(part.top + height.max(1)),
        ..part
    }
}

/// What is left of a picture of `part` at `rect` where nothing is seen
/// outside `within`. `None`: nothing.
fn inside(rect: Rect, part: RECT, within: Rect) -> Option<(Rect, RECT)> {
    // Along one side: where it begins and how long it is, and the same of
    // the window.
    let along = |at: (i32, i32), of: (i32, i32), bounds: (i32, i32)| {
        let (from, to) = (at.0.max(bounds.0), (at.0 + at.1).min(bounds.0 + bounds.1));
        let source = |point: i32| {
            of.0 + (i64::from(point - at.0) * i64::from(of.1 - of.0) / i64::from(at.1.max(1)))
                as i32
        };
        (from < to).then(|| ((from, to - from), (source(from), source(to))))
    };
    let (x, across) = along(
        (rect.x, rect.width),
        (part.left, part.right),
        (within.x, within.width),
    )?;
    let (y, down) = along(
        (rect.y, rect.height),
        (part.top, part.bottom),
        (within.y, within.height),
    )?;
    Some((
        Rect::new(x.0, y.0, x.1, y.1),
        RECT {
            left: across.0,
            top: down.0,
            right: across.1.max(across.0 + 1),
            bottom: down.1.max(down.0 + 1),
        },
    ))
}

/// Show `part` of the window at `rect` on the screen.
fn show_picture(stand_in: &StandIn, rect: Rect, part: RECT) -> bool {
    let part = match stand_in.fit {
        Fit::Scaled => part,
        Fit::Cut => cut(part, (rect.width, rect.height)),
    };
    let (rect, part, seen) = match stand_in.within.map(|within| inside(rect, part, within)) {
        Some(Some((rect, part))) => (rect, part, true),
        Some(None) => (rect, part, false),
        None => (rect, part, true),
    };
    let properties = DWM_THUMBNAIL_PROPERTIES {
        dwFlags: DWM_TNP_RECTDESTINATION
            | DWM_TNP_RECTSOURCE
            | DWM_TNP_OPACITY
            | DWM_TNP_VISIBLE
            | DWM_TNP_SOURCECLIENTAREAONLY,
        rcDestination: RECT {
            left: rect.x - stand_in.origin.0,
            top: rect.y - stand_in.origin.1,
            right: rect.x - stand_in.origin.0 + rect.width.max(1),
            bottom: rect.y - stand_in.origin.1 + rect.height.max(1),
        },
        rcSource: part,
        opacity: stand_in.alpha,
        fVisible: seen.into(),
        fSourceClientAreaOnly: false.into(),
    };
    // SAFETY: the thumbnail is this program's own.
    unsafe { DwmUpdateThumbnailProperties(stand_in.thumbnail, &properties) }.is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_is_held_as_long_as_the_longer_of_two_places() {
        let (small, large) = (Rect::new(500, 0, 300, 400), Rect::new(100, 0, 700, 400));
        assert_eq!(hold_for(small, large), large, "one that grows is there");
        assert_eq!(hold_for(large, small), large, "one that shrinks stays");
        // Wider and less high: each side by itself.
        assert_eq!(
            hold_for(Rect::new(0, 0, 300, 800), Rect::new(0, 400, 600, 400)),
            Rect::new(0, 0, 600, 800)
        );
    }

    #[test]
    fn nothing_of_a_picture_is_seen_outside_its_display() {
        let part = RECT {
            left: 10,
            top: 0,
            right: 1010,
            bottom: 800,
        };
        let display = Rect::new(0, 0, 1000, 1000);
        // Half as large as the window, a quarter of it beyond the left edge.
        let shown = inside(Rect::new(-125, 100, 500, 400), part, display).unwrap();
        assert_eq!(shown.0, Rect::new(0, 100, 375, 400));
        assert_eq!((shown.1.left, shown.1.right), (260, 1010));
        assert_eq!((shown.1.top, shown.1.bottom), (0, 800));
        // All of it, and none.
        let whole = Rect::new(100, 100, 500, 400);
        assert_eq!(inside(whole, part, display), Some((whole, part)));
        assert_eq!(inside(Rect::new(1000, 0, 500, 400), part, display), None);
    }

    #[test]
    fn a_cut_picture_is_as_large_as_its_place() {
        let part = RECT {
            left: 7,
            top: 0,
            right: 607,
            bottom: 400,
        };
        let shown = cut(part, (200, 390));
        assert_eq!((shown.left, shown.right), (7, 207));
        assert_eq!((shown.top, shown.bottom), (0, 390));
        // No more than there is of the window.
        assert_eq!(cut(part, (620, 410)), part);
    }
}
