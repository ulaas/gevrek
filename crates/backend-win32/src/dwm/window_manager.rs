use super::composed;
use super::{
    animations as animation_styles, rules::WindowInfo as RuleWindowInfo, DwmAnimationType,
    RuleEngine, RuntimeAnimationScheduler, TransitionScope,
};
use crate::node_editor::BorderStyle;
use crate::settings::{
    AnimationProfile, RuleColor, ShadowPolicy, StackbarProfile, WindowTransitionStyle,
};
use crate::window_kind::class_of;
use anyhow::Result;
use gevrek_engine::stackbar_tabs::{
    tab_at as stackbar_tab_index_at, tab_spans as stackbar_tab_rects,
};
pub use gevrek_model::platform::windows::{SystemBackdrop, WindowCorner};
use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::BOOL;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Windows are identified by the model's `WindowId` (decision D2, stage 1:
/// it carries the HWND value). The name stays for the existing code.
pub use gevrek_model::ids::WindowId as WindowHandle;

mod borders;
mod fullscreen;
mod identity;
mod look;
mod maximized;
mod motion;
mod out_of_sight;
mod overview_of_windows;
mod pictures;
mod placing;
mod stackbars;
mod stacking;

use placing::*;

/// Why gevrek leaves a window alone (`WindowManager::ignore_reason`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IgnoreReason {
    /// One of gevrek's own windows, by its class.
    Own(String),
    /// It is on a display the configuration switches off.
    UnmanagedDisplay,
    /// What it is: a menu, a tooltip, a dialog of another window.
    Kind(crate::window_kind::Kind),
    /// Its program runs as an administrator, and no helper does.
    Elevated,
    /// Out of sight (another virtual desktop, a program not yet shown),
    /// and a rule leaves it alone so.
    Cloaked(String),
    /// A rule leaves it alone.
    Rule(String),
    /// It is gone.
    Gone,
    /// No rules are there yet, and its title says so.
    Fallback(&'static str),
}

impl IgnoreReason {
    /// Whether this comes for what passes by as the pointer does (a menu,
    /// a tooltip): said at trace only.
    pub fn passes_by(&self) -> bool {
        matches!(self, IgnoreReason::Kind(_) | IgnoreReason::Gone)
    }
}

impl std::fmt::Display for IgnoreReason {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            IgnoreReason::Own(class) => write!(f, "it is one of gevrek's own (class {class})"),
            IgnoreReason::UnmanagedDisplay => {
                write!(f, "it is on a display the configuration leaves alone")
            }
            IgnoreReason::Kind(kind) => write!(f, "it is no window of its own ({kind:?})"),
            IgnoreReason::Elevated => write!(
                f,
                "its program runs as an administrator, and no helper for such windows answers"
            ),
            IgnoreReason::Cloaked(rule) => write!(f, "it is cloaked, and {rule} leaves it alone"),
            IgnoreReason::Rule(rule) => write!(f, "{rule} leaves it alone"),
            IgnoreReason::Gone => write!(f, "it is gone"),
            IgnoreReason::Fallback(why) => write!(f, "{why}"),
        }
    }
}

/// HWND conversions. Windows-only, so they live here and never in the model
/// or the engine.
/// From where a workspace slides in so that it is seen on no display but
/// its own: the offset asked for where the windows, set aside by it, lie
/// on no other display; else the same to the other side, then from below,
/// then from above (by the height of its own display). `None`: there is a
/// display on every side, and it does not slide.
///
/// `displays` and `targets` are rectangles (x, y, width, height); the
/// workspace's own display is the one its first window's middle is on.
pub fn slide_clear_of_displays(
    displays: &[(i32, i32, i32, i32)],
    targets: &[(i32, i32, i32, i32)],
    asked: (i32, i32),
) -> Option<(i32, i32)> {
    let holds = |display: &(i32, i32, i32, i32), x: i32, y: i32| {
        x >= display.0 && x < display.0 + display.2 && y >= display.1 && y < display.1 + display.3
    };
    let first = targets.first()?;
    let middle = (first.0 + first.2 / 2, first.1 + first.3 / 2);
    let own = displays
        .iter()
        .position(|display| holds(display, middle.0, middle.1));
    let overlaps = |a: &(i32, i32, i32, i32), b: &(i32, i32, i32, i32)| {
        a.0 < b.0 + b.2 && b.0 < a.0 + a.2 && a.1 < b.1 + b.3 && b.1 < a.1 + a.3
    };
    let clear = |offset: (i32, i32)| {
        targets.iter().all(|target| {
            let aside = (target.0 + offset.0, target.1 + offset.1, target.2, target.3);
            displays
                .iter()
                .enumerate()
                .all(|(index, display)| Some(index) == own || !overlaps(&aside, display))
        })
    };
    let height = own.map_or(first.3, |index| displays[index].3);
    let across = if asked.0 != 0 { asked.0 } else { asked.1 };
    [
        asked,
        (-asked.0, -asked.1),
        (0, height.max(1) * if across < 0 { -1 } else { 1 }),
        (0, -height.max(1) * if across < 0 { -1 } else { 1 }),
    ]
    .into_iter()
    .find(|offset| *offset != (0, 0) && clear(*offset))
}

/// Whether the scrolling layout has to show whole columns only: where a
/// column that reaches past its display's left or right edge would be
/// seen on another display (two displays whose heights overlap, so that
/// one lies beside the other). With one display, or displays one above
/// the other, a column may lie partly off the desktop, where nobody
/// sees it, and the strip scrolls freely.
pub fn columns_must_be_whole(displays: &[(i32, i32, i32, i32)]) -> bool {
    displays.iter().enumerate().any(|(at, one)| {
        displays
            .iter()
            .skip(at + 1)
            .any(|other| one.1 < other.1 + other.3 && other.1 < one.1 + one.3)
    })
}

/// The part of a window that lies on its display, in the window's own
/// coordinates (what a window's shape is given in): `None` where all of
/// it does, and the window needs no shape. Rectangles are (left, top,
/// right, bottom). A window that lies wholly outside has an empty part.
pub fn part_on_display(
    window: (i32, i32, i32, i32),
    display: (i32, i32, i32, i32),
) -> Option<(i32, i32, i32, i32)> {
    let inside = (
        window.0.max(display.0),
        window.1.max(display.1),
        window.2.min(display.2),
        window.3.min(display.3),
    );
    if inside == window {
        return None;
    }
    let (right, bottom) = (inside.2.max(inside.0), inside.3.max(inside.1));
    Some((
        inside.0 - window.0,
        inside.1 - window.1,
        right - window.0,
        bottom - window.1,
    ))
}

/// How one workspace gives way to another on a desktop whose windows are
/// seen wherever they are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorkspaceWays {
    /// From where the new one's windows come (set aside by this much
    /// first); `None`: they are in their places at once.
    pub come: Option<(i32, i32)>,
    /// Where to the old one's windows go before they are hidden; `None`:
    /// they are hidden at once.
    pub go: Option<(i32, i32)>,
    /// The old one fades as the new one appears; nothing moves.
    pub fade: bool,
}

/// The ways for a change of workspace (`desktop.animations.workspace_style`):
/// sideways, up and down (by the height of the workspace's display, the
/// way the sideways offset points), or a fade. The new one comes from a
/// side where no other display is (`slide_clear_of_displays`); the old one
/// goes out the opposite way, and only where that way is clear of other
/// displays too (else it is hidden at once, as it always was).
pub fn workspace_ways(
    style: gevrek_model::settings::WorkspaceTransitionStyle,
    displays: &[(i32, i32, i32, i32)],
    incoming: &[(i32, i32, i32, i32)],
    outgoing: &[(i32, i32, i32, i32)],
    asked: (i32, i32),
) -> WorkspaceWays {
    use gevrek_model::settings::WorkspaceTransitionStyle as Style;
    if style == Style::Fade {
        return WorkspaceWays {
            come: None,
            go: None,
            fade: true,
        };
    }
    let asked = match style {
        Style::SlideVertical => {
            let first = incoming.first().or(outgoing.first());
            let height = first.map_or(0, |rect| {
                let middle = (rect.0 + rect.2 / 2, rect.1 + rect.3 / 2);
                displays
                    .iter()
                    .find(|display| {
                        middle.0 >= display.0
                            && middle.0 < display.0 + display.2
                            && middle.1 >= display.1
                            && middle.1 < display.1 + display.3
                    })
                    .map_or(rect.3, |display| display.3)
            });
            let across = if asked.0 != 0 { asked.0 } else { asked.1 };
            (0, height * across.signum())
        }
        _ => asked,
    };
    let come = slide_clear_of_displays(displays, incoming, asked);
    let opposite = match come {
        Some((x, y)) => (-x, -y),
        None => (-asked.0, -asked.1),
    };
    // The opposite way, or, where a display lies that way, up or down
    // (as the new one may come from below or above for the same reason).
    // Never the way the new one comes from: the two would cross. Before,
    // an old workspace whose way out was taken by a display was hidden at
    // once: beside another display, a change one way moved and a change
    // the other way did not, and a change to a workspace with no window
    // on it showed nothing at all.
    let height = outgoing.first().map_or(0, |rect| {
        let middle = (rect.0 + rect.2 / 2, rect.1 + rect.3 / 2);
        displays
            .iter()
            .find(|display| {
                middle.0 >= display.0
                    && middle.0 < display.0 + display.2
                    && middle.1 >= display.1
                    && middle.1 < display.1 + display.3
            })
            .map_or(rect.3, |display| display.3)
    });
    let go = [opposite, (0, height), (0, -height)]
        .into_iter()
        .filter(|way| *way != (0, 0) && *way != (-opposite.0, -opposite.1))
        .find(|way| slide_clear_of_displays(displays, outgoing, *way) == Some(*way));
    WorkspaceWays {
        come,
        go,
        fade: false,
    }
}

/// How long the windows of a workspace that gives way stay shown where
/// nothing moves (`begin_workspace_transition`): until those of the one
/// that comes are drawn.
const HELD_FOR_THE_NEXT: Duration = Duration::from_millis(120);

/// The windows of a workspace that gives way to another, between being
/// asked to hide and being hidden.
#[derive(Clone, Default)]
struct GoingOut {
    /// The windows asked to hide next are kept shown until
    /// `begin_workspace_transition` (`workspace_gives_way`).
    expected: bool,
    /// Asked to hide and not hidden yet: the window and where it belongs.
    waiting: Vec<(WindowHandle, crate::dwm::container::Rect)>,
    /// On their way out: where each belongs, how solid it was (where it
    /// fades), and when it is hidden.
    leaving: HashMap<WindowHandle, (crate::dwm::container::Rect, Option<u8>, Instant)>,
}

/// When the desktop was last given the keyboard on purpose (a workspace
/// with no window is shown).
static DESKTOP_KEPT: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);

/// Whether the desktop was given the keyboard on purpose a moment ago.
/// Windows, when the window with the keyboard is hidden, gives the keyboard
/// to a window of its own choosing (on another display, as likely as not):
/// for this moment such a window is not let have it.
pub fn desktop_kept_just_now() -> bool {
    DESKTOP_KEPT
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .is_some_and(|when| when.elapsed() < std::time::Duration::from_millis(700))
}

/// A window is given the keyboard on purpose: the desktop no longer is to
/// keep it.
pub fn desktop_no_longer_kept() {
    *DESKTOP_KEPT
        .lock()
        .unwrap_or_else(|error| error.into_inner()) = None;
}

/// Whether a top-level window is where the desktop begins, going down
/// the order the windows lie in: Explorer's desktop, or a surface of the
/// shell kept below the windows (the one the zones are drawn on). No
/// program's window belongs below it.
fn is_desktop_band(hwnd: HWND) -> bool {
    // SAFETY: plain queries of a window; the buffer outlives the call.
    unsafe {
        let class = class_of(hwnd);
        desktop_band_class(&class)
            && GetWindowLongW(hwnd, GWL_EXSTYLE) & WS_EX_TOPMOST.0 as i32 == 0
            && IsWindowVisible(hwnd).as_bool()
    }
}

/// The classes of the windows the desktop is made of: Explorer's, and the
/// shell's surfaces (`Gevrek_Shell_<name>`, `gevrek_shellkit::place`; of
/// those, only the ones kept below the windows are not topmost). Not the
/// shell's menus, hints or backdrops, whose classes begin otherwise.
fn desktop_band_class(class: &str) -> bool {
    matches!(class, "Progman" | "WorkerW") || class.starts_with("Gevrek_Shell_")
}

pub trait HwndExt {
    fn to_hwnd(self) -> HWND;
    fn from_hwnd(hwnd: HWND) -> Self;
}

impl HwndExt for WindowHandle {
    fn to_hwnd(self) -> HWND {
        HWND(super::hwnd_map::hwnd_of(self.0) as *mut core::ffi::c_void)
    }

    /// The id of the window that has this HWND now. A reused HWND value is
    /// a different id than the destroyed window had (see `hwnd_map`).
    fn from_hwnd(hwnd: HWND) -> Self {
        WindowHandle(super::hwnd_map::id_for(hwnd.0 as isize))
    }
}

/// Visible frame rect `(x, y, width, height)` of a window, derived from its
/// `GetWindowRect` bounds `(left, top, right, bottom)` and the invisible DWM
/// frame insets `(left, top, right, bottom)`.
///
/// This is the single authoritative conversion from a raw window rect to the
/// visible area a border must hug; every border placement path uses it.
fn visible_frame_rect(
    window_rect: (i32, i32, i32, i32),
    frame_insets: (i32, i32, i32, i32),
) -> (i32, i32, i32, i32) {
    let (left, top, right, bottom) = window_rect;
    let (inset_left, inset_top, inset_right, inset_bottom) = frame_insets;
    (
        left + inset_left,
        top + inset_top,
        (right - left) - inset_left - inset_right,
        (bottom - top) - inset_top - inset_bottom,
    )
}

/// Border window rect `(x, y, width, height)` surrounding a visible frame
/// rect `(x, y, width, height)`. A positive `border_offset` pushes the border
/// outward, a negative one pulls it over the window edge.
fn border_rect_around_frame(
    frame: (i32, i32, i32, i32),
    border_width: i32,
    border_offset: i32,
) -> (i32, i32, i32, i32) {
    let (x, y, width, height) = frame;
    let grow = border_width + border_offset;
    (x - grow, y - grow, width + grow * 2, height + grow * 2)
}

/// What is seen of a window whose whole rectangle is `outer`, with
/// `insets` of it (left, top, right, bottom) a frame that is not seen;
/// `asked` where nothing would be left of it (a window that is
/// minimised, or one that cannot be asked).
fn seen_frame(
    outer: (i32, i32, i32, i32),
    insets: (i32, i32, i32, i32),
    asked: crate::dwm::container::Rect,
) -> crate::dwm::container::Rect {
    let (x, y, width, height) = outer;
    let (left, top, right, bottom) = insets;
    let (width, height) = (width - left - right, height - top - bottom);
    if width <= 0 || height <= 0 {
        return asked;
    }
    crate::dwm::container::Rect::new(x + left, y + top, width, height)
}

/// A border's top and height when it goes around a strip of tabs above
/// its window too (`strip` pixels high; none: as they are).
fn border_rect_with_strip(top: i32, height: i32, strip: i32) -> (i32, i32) {
    (top - strip.max(0), height + strip.max(0))
}

/// How far a strip of tabs reaches down behind its window, so that the
/// window's round upper corners show the strip and not what lies behind:
/// the radius of a window's corners, at the display's scale.
fn stackbar_overlap(dpi: u32) -> i32 {
    (8 * dpi.max(96) as i32 + 48) / 96
}

/// Border window rect for a raw `GetWindowRect` rect plus frame insets.
/// Combines [`visible_frame_rect`] and [`border_rect_around_frame`].
fn border_rect_for_window(
    window_rect: (i32, i32, i32, i32),
    frame_insets: (i32, i32, i32, i32),
    border_width: i32,
    border_offset: i32,
) -> (i32, i32, i32, i32) {
    border_rect_around_frame(
        visible_frame_rect(window_rect, frame_insets),
        border_width,
        border_offset,
    )
}

pub use gevrek_engine::decoration::{invisible_border_content_rect, stackbar_content_rect};

/// Give a window its shape; whether it took it. A region is the system's
/// once a window has taken it; one that was not taken (the window is
/// gone) is let go of here, and one that could not be made changes
/// nothing.
///
/// # Safety
/// `region` is a region nothing else holds or lets go of, or none. It is
/// not the caller's after this, taken or not.
pub(super) unsafe fn give_region(hwnd: HWND, region: HRGN) -> bool {
    if region.is_invalid() {
        return false;
    }
    let taken = SetWindowRgn(hwnd, Some(region), true) != 0;
    if !taken {
        let _ = DeleteObject(region.into());
    }
    taken
}

/// A square ring region `thickness` pixels wide inside the given rect.
///
/// # Safety
/// Nothing is asked of who calls: the region is theirs to give to a
/// window or to let go of.
unsafe fn rect_ring_region(x: i32, y: i32, width: i32, height: i32, thickness: i32) -> HRGN {
    let outer = CreateRectRgn(x, y, x + width, y + height);
    if thickness * 2 >= width || thickness * 2 >= height {
        return outer; // Ring fills the whole rect; nothing to cut out.
    }
    let inner = CreateRectRgn(
        x + thickness,
        y + thickness,
        x + width - thickness,
        y + height - thickness,
    );
    let _ = CombineRgn(Some(outer), Some(outer), Some(inner), RGN_DIFF);
    let _ = DeleteObject(inner.into());
    outer
}

/// The colour and strength of a border's window. (One the compositor
/// draws has them in its picture, which `apply_border_window_region` gives
/// it; the window itself is as solid as can be.)
///
/// # Safety
/// `border_hwnd` is a border window of this thread, or was.
unsafe fn tone_border_window(border_hwnd: HWND, color: (u8, u8, u8), alpha: u8) {
    let solid = if composed::draws(border_hwnd) {
        composed::tone(border_hwnd, color, alpha);
        255
    } else {
        alpha
    };
    let _ = SetLayeredWindowAttributes(border_hwnd, COLORREF(0), solid, LWA_ALPHA);
}

pub use gevrek_model::window::WindowInfo;

/// The overview of a workspace's windows, while it is shown: the window
/// behind the pictures, and the pictures (`dwm::overview`).
struct Overview {
    backdrop: super::overview::Backdrop,
    /// The windows that are shown, each with where its picture is.
    items: Vec<(WindowHandle, crate::dwm::container::Rect)>,
    /// The one that is pointed at.
    marked: Option<usize>,
    /// The window that had the keyboard before.
    before: Option<WindowHandle>,
    opened: Instant,
    /// It goes on until the space is gone near to or is not shown any more
    /// (`SpaceDefaults::stays_far`), wherever the keyboard goes meanwhile.
    stays: bool,
    titles: HashMap<WindowHandle, String>,
    /// When the titles were last read.
    titled: Instant,
    /// Of a space: the canvas from far away, whose pictures `items` are.
    far: Option<gevrek_engine::far_view::FarView>,
}

impl Overview {
    /// The pictures of a space are where the far view has them now, and
    /// the one that is pointed at still is.
    fn follow_far_view(&mut self) {
        let Some(far) = &self.far else {
            return;
        };
        let marked = self.marked_window();
        self.items = far
            .pictures()
            .iter()
            .map(|picture| (picture.window, picture.rect))
            .collect();
        self.mark_window(marked);
    }

    fn marked_window(&self) -> Option<WindowHandle> {
        self.items.get(self.marked?).map(|(window, _)| *window)
    }

    fn mark_window(&mut self, window: Option<WindowHandle>) {
        self.marked =
            window.and_then(|window| self.items.iter().position(|(one, _)| *one == window));
    }

    /// The pictures as the window behind them draws around them.
    fn shown(&self) -> Vec<super::overview::Shown> {
        let pictures = self.far.as_ref().map(|far| far.pictures());
        let titled = |window: WindowHandle| {
            pictures.as_ref().is_none_or(|pictures| {
                pictures
                    .iter()
                    .any(|picture| picture.window == window && picture.titled)
            })
        };
        self.items
            .iter()
            .map(|(window, rect)| super::overview::Shown {
                rect: *rect,
                title: match self.titles.get(window) {
                    Some(title) if titled(*window) => title.clone(),
                    _ => String::new(),
                },
            })
            .collect()
    }
}

/// How an overview ends.
#[derive(Debug, Clone, Copy, PartialEq)]
enum OverviewEnd {
    /// With this window chosen: it gets the keyboard.
    Chosen(WindowHandle),
    /// The person went near enough to a part of a space: the view is
    /// there, and this window has the keyboard.
    There {
        camera: (i32, i32),
        window: WindowHandle,
    },
    /// With none chosen: the window that had the keyboard has it again.
    Back,
    /// The keyboard went elsewhere meanwhile: it stays there.
    Away,
}

/// (A copy of the window manager's state does not own the overview's
/// window, as with `aura::Auras`: it has none.)
#[derive(Default)]
struct OverviewShown(Option<Overview>);

impl Clone for OverviewShown {
    fn clone(&self) -> Self {
        Self(None)
    }
}
/// A rectangle of the desktop: its left, its top, how wide, how high.
pub type Place = (i32, i32, i32, i32);

/// The frame Windows keeps unseen around a window: at its left, its top,
/// its right and its bottom.
type FrameInsets = (i32, i32, i32, i32);

/// How long the frame around a window is kept for the frames of a
/// motion before Windows is asked again.
const INSETS_KEPT_FOR: std::time::Duration = std::time::Duration::from_secs(1);

/// Whether the shell keeps a window from sight: a Store app's that was
/// closed (its window stays, shown as far as `IsWindowVisible` knows), or
/// one on another of Windows' own desktops. Not one cloaked by a program.
fn cloaked_by_the_shell(hwnd: HWND) -> bool {
    let mut cloaked: u32 = 0;
    // SAFETY: a plain question about a window that may be gone; the number
    // is ours.
    unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            &mut cloaked as *mut _ as *mut _,
            std::mem::size_of::<u32>() as u32,
        )
    }
    .is_ok()
        && cloaked & DWM_CLOAKED_SHELL != 0
}

/// The longest a window's first border waits for the window to be drawn
/// (`borders_after_first_paint`): a program that is slow to draw, or
/// never says it has, still gets its border.
const FIRST_PAINT_LONGEST: Duration = Duration::from_millis(500);

/// A window whose first border waits for the window to be drawn.
#[derive(Debug, Clone, Copy)]
struct FirstPaint {
    since: Instant,
    /// Where the window was at the last look: it is drawn where it
    /// stays, not on its way there.
    rect: Option<(i32, i32, i32, i32)>,
}

#[derive(Clone)]
pub struct WindowManager {
    windows: HashMap<WindowHandle, WindowInfo>,
    /// Metadata captured the first time a window is observed. Unlike live
    /// titles, these values do not change during the window's lifetime.
    initial_window_metadata: HashMap<WindowHandle, (String, String)>,
    /// First observed client size, used by Dwindle pseudotiling.
    preferred_window_sizes: HashMap<WindowHandle, (i32, i32)>,
    /// The smallest size each window's program lets it have, as it said
    /// when it was first asked (asking is a message to the program, so
    /// it is asked once): `None`, it named none or did not answer.
    smallest_window_sizes: RefCell<HashMap<WindowHandle, Option<(i32, i32)>>>,
    /// The boxes (to minimise, to maximise) gevrek took from a window's
    /// title bar, by window: exactly those are given back.
    caption_buttons_removed: RefCell<HashMap<WindowHandle, i32>>,
    /// The windows gevrek put above all others (kept on top) that were
    /// not so before: exactly those are let down again when gevrek stops.
    /// (They stayed above everything after it, and a window clicked never
    /// came in front of them.)
    made_topmost: RefCell<std::collections::HashSet<WindowHandle>>,
    /// Whether the windows of programs that run as an administrator have
    /// a border of their own colours (`marks`).
    mark_elevated: bool,
    /// The windows of a workspace that is giving way to another.
    going_out: GoingOut,
    /// The windows of such a workspace that go out as pictures of
    /// themselves (`workspace_slides_as_pictures`): their picture stays until
    /// they are hidden, or until this moment at the latest.
    pictures_going: HashMap<WindowHandle, Instant>,
    /// The windows whose shadow and glow are left out while they slide
    /// with their workspace (`workspace_slides_without_shadows`).
    effects_resting: HashSet<WindowHandle>,
    /// The windows gevrek has asked to be shown again that Windows does
    /// not call visible yet (`borders_come_into_sight`).
    coming_into_sight: HashSet<WindowHandle>,
    /// The windows that have a border for the first time and have not
    /// been drawn yet: the border is not seen before the window is
    /// (`borders_after_first_paint`).
    first_paint: HashMap<WindowHandle, FirstPaint>,
    /// The overview of a workspace's windows, while it is shown.
    overview: OverviewShown,
    /// The windows of an overview that is over, whose pictures are on
    /// their way back: the borders are back when they have arrived.
    overview_leaving: HashSet<WindowHandle>,
    /// Of those, the windows of a space: their pictures are on their way
    /// to where the windows will be, and keep to it whatever the layout
    /// does with the windows meanwhile.
    space_landing: HashSet<WindowHandle>,
    /// Windows gevrek has hidden that are shown, see-through, for as long
    /// as an overview has a picture of them (a hidden window's picture
    /// does not go on). They count as hidden all the while, and are hidden
    /// again when their picture goes.
    shown_for_pictures: HashSet<WindowHandle>,
    /// What was done to a space from far away, for the engine to take.
    pub(crate) canvas_changes: Vec<gevrek_engine::far_view::CanvasChange>,
    /// What was hidden along with the window it belongs to (the dialogs a
    /// window has open, when the window is put away with its workspace):
    /// shown again when that window is.
    hidden_with_owner: RefCell<HashMap<WindowHandle, Vec<WindowHandle>>>,
    /// Where each window that gevrek has hidden belongs: where it was when
    /// it was hidden, or where gevrek has put it since. A hidden window is
    /// moved by messages its program answers when it gets to them, and
    /// what Windows says of where it is can be a place it only passed
    /// through (`hidden_place`).
    hidden_places: RefCell<HashMap<WindowHandle, crate::dwm::container::Rect>>,
    /// The windows that are cut at their display's edge (a column of the
    /// scrolling layout that reaches past it), each with the window's
    /// place and the display it was last cut for.
    cut: RefCell<HashMap<WindowHandle, (Place, Place)>>,
    /// When each of them was last cut anew, and how often its shape was
    /// another since and was given again.
    cut_since: RefCell<HashMap<WindowHandle, (Instant, u8)>>,
    /// The windows that are to be cut, as the last pass had them, and their
    /// displays: one that is shown as a whole picture of itself meanwhile
    /// (in an overview) is cut before it is seen again.
    to_cut: RefCell<HashMap<WindowHandle, Place>>,
    /// The windows with something around them (a border, a glow, a strip of
    /// tabs) that is cut at their display's edge, and that display.
    trimmed: RefCell<HashMap<WindowHandle, Place>>,
    /// Those of them whose title bar the system draws, and those that draw
    /// all of themselves: the system is told to draw no frame while they
    /// are cut (what it draws of another program's window takes no shape),
    /// and told to again when they are whole.
    plain_frame: RefCell<HashSet<WindowHandle>>,
    /// Those of them without the system's frame, and the corners they asked
    /// for. (Without it a window that asked for none in particular would be
    /// square: it is given round ones while it is cut.)
    corners_kept: RefCell<HashMap<WindowHandle, i32>>,
    /// Those of them around which the system's thin outline has no colour
    /// while they are cut. (Around another program's window it is drawn as
    /// large as the window is, whatever its shape: it was seen on the
    /// display beside.)
    no_outline: RefCell<HashSet<WindowHandle>>,
    border_windows: HashMap<WindowHandle, BorderInfo>, // Maps target window -> border info
    border_hwnd_set: HashSet<WindowHandle>,            // O(1) lookup for "is this a border window?"
    /// Shadow, glow, gradient border and tint of the bordered windows.
    auras: RefCell<super::aura::Auras>,
    /// The tiles as they are shown while a tiled window is dragged to
    /// trade places (`desktop.tile_swap`).
    swap_marks: super::swap_marks::SwapMarks,
    /// The frames around the windows of the motion that is going on, as
    /// Windows gave them at its start (`frame_offsets_in_motion`), and
    /// whether a frame of a motion is being placed just now.
    insets_kept: RefCell<HashMap<isize, (FrameInsets, Instant)>>,
    insets_in_motion: std::cell::Cell<bool>,
    /// The borders of the windows of the motion that is going on, each
    /// as large as it was when it was last looked at and found in sight
    /// (and when that was): one that is as large in the next frame only
    /// moves.
    borders_in_motion: HashMap<isize, ((i32, i32), Instant)>,
    /// Stackbar windows keyed by the container's focused window handle.
    stackbar_windows: HashMap<WindowHandle, StackbarInfo>,
    /// O(1) lookup for "is this a stackbar window?" Kept separate from
    /// `border_hwnd_set` because that set is rebuilt from `border_windows`.
    stackbar_hwnd_set: HashSet<WindowHandle>,
    /// Tab clicks queued by the stackbar window procedure; the runtime loop
    /// drains them and dispatches the group-focus path.
    stackbar_click_queue: Arc<Mutex<Vec<(WindowHandle, usize)>>>,
    rule_engine: Option<Arc<Mutex<RuleEngine>>>, // Optional RuleEngine for filtering
    fullscreen_windows: HashMap<WindowHandle, FullscreenRestore>,
    /// The windows gevrek maximized (`maximize_window`): each fills the
    /// room its display has for windows, and is not maximized as Windows
    /// maximizes (which knows nothing of the room kept for a panel, and
    /// leaves a window that is not to be moved).
    filled: RefCell<HashMap<WindowHandle, Filled>>,
    /// The windows asked to leave Windows' own maximizing that were not
    /// seen to have left it yet, and when they were asked
    /// (`own_maximize_taken_back`).
    unzooming: HashMap<WindowHandle, Instant>,
    /// Where the windows go back to that left Windows' own maximizing as
    /// large as they were in it, to be maximized as gevrek does it at
    /// once (`unzoomed_in_place`, taken by `maximize_window`).
    unzoomed_from: HashMap<WindowHandle, crate::dwm::container::Rect>,
    /// The windows that faded out with their workspace and were asked to
    /// hide: how solid each is once it is hidden, and when that is no
    /// longer waited for (`solid_once_hidden`).
    solid_later: HashMap<WindowHandle, (u8, Instant)>,
    /// Windows whose title bar (`WS_CAPTION`) Gevrek removed, keyed to the
    /// original style so it can be restored exactly.
    title_bar_hidden: HashMap<WindowHandle, i32>,
    window_alphas: HashMap<WindowHandle, u8>,
    /// Windows for which Gevrek added `WS_EX_LAYERED`.
    ///
    /// Applying that style to an otherwise opaque DirectComposition window can
    /// turn its client area black. Track ownership so alpha 255 restores native
    /// composition and never removes a style that belonged to the application.
    gevrek_layered_windows: HashSet<WindowHandle>,
    window_border_colors: HashMap<WindowHandle, RuleColor>,
    window_caption_colors: HashMap<WindowHandle, RuleColor>,
    window_backdrops: HashMap<WindowHandle, SystemBackdrop>,
    window_corners: HashMap<WindowHandle, WindowCorner>,
    window_shadows: HashMap<WindowHandle, ShadowPolicy>,
    animation_scheduler: RuntimeAnimationScheduler,
    /// Per-window identity (pid, class, executable path), resolved once.
    /// Rule matching used to open the owning process for every check, i.e.
    /// for every title change of every window.
    identities: RefCell<HashMap<WindowHandle, WindowIdentity>>,
    /// Appearance before an exit animation, kept until the close is verified.
    exit_restore: HashMap<WindowHandle, ExitRestore>,
    /// The windows whose way out ends in being minimised, not closed.
    minimise_after_exit: std::collections::HashSet<WindowHandle>,
    /// Windows sent `WM_CLOSE` after an exit animation, with the time after
    /// which a window that is still alive (it cancelled the close, e.g. with
    /// a "save changes?" prompt) gets its appearance back.
    close_checks: HashMap<WindowHandle, (Instant, ExitRestore)>,
    /// The windows that are coming in, each seen as a picture of itself
    /// while it is unseen in its place (`stand_in`).
    stand_ins: super::stand_in::StandIns,
}

/// The border of a window of a program that runs as an administrator:
/// crimson, and a lighter red while it has the keyboard.
const ELEVATED: (u8, u8, u8) = (220, 20, 60);
const ELEVATED_FOCUSED: (u8, u8, u8) = (255, 99, 112);
/// No glow at all (around such a window).
const NO_GLOW: gevrek_engine::contract::GlowStrength = gevrek_engine::contract::GlowStrength {
    radius: 0,
    opacity: 0,
    inactive_opacity: 0,
};

/// What never changes for the lifetime of a window.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WindowIdentity {
    pub pid: u32,
    pub class: String,
    pub path: String,
}

/// How long a window may take to close after `WM_CLOSE` before an exit
/// animation is undone.
const CLOSE_CHECK_DELAY: Duration = Duration::from_secs(1);

#[derive(Debug, Clone, Copy)]
struct ExitRestore {
    rect: crate::dwm::container::Rect,
    alpha: u8,
}

pub use gevrek_engine::rules::RuleResolutionScope;

#[derive(Debug, Clone, Copy)]
struct FullscreenRestore {
    rect: RECT,
    style: i32,
    ex_style: i32,
    was_maximized: bool,
}

/// A window gevrek maximized.
#[derive(Debug, Clone, Copy, Default)]
struct Filled {
    /// Where it goes back to: where it was, and since then wherever it
    /// was placed (a tiled window's tile). `None` until that is known (a
    /// window Windows had maximized is asked once it has left that).
    restore: Option<crate::dwm::container::Rect>,
    /// The room it was given; `None` before it was given one.
    at: Option<crate::dwm::container::Rect>,
}

/// How long a window that faded out is waited for to hide before it is
/// solid again all the same (one that Windows does not let be hidden is
/// not to stay on the screen unseen).
const HIDDEN_AT_THE_LATEST: Duration = Duration::from_secs(2);

/// How long a window asked to leave Windows' own maximizing is not asked
/// again while it is still seen in it (a program that is busy carries the
/// asking out when it gets to it).
const UNZOOM_PATIENCE: Duration = Duration::from_secs(1);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WindowAlphaAction {
    RestoreNative,
    ApplyLayered,
    SkipApplicationOwnedLayered,
}

fn window_alpha_action(alpha: u8, layered: bool, gevrek_owned: bool) -> WindowAlphaAction {
    if alpha == 255 {
        WindowAlphaAction::RestoreNative
    } else if layered && !gevrek_owned {
        WindowAlphaAction::SkipApplicationOwnedLayered
    } else {
        WindowAlphaAction::ApplyLayered
    }
}

pub use gevrek_engine::contract::StackbarContainerState;

#[derive(Clone)]
struct StackbarInfo {
    stackbar_hwnd: WindowHandle,
    /// How high the strip is above its window (what the window's frame
    /// reaches over).
    height: i32,
}

/// Paint/click state owned by a stackbar window procedure. Heap-allocated per
/// stackbar window; the pointer lives in `GWLP_USERDATA` and is reclaimed on
/// `WM_DESTROY`.
struct StackbarWndData {
    titles: Vec<String>,
    focused_tab: usize,
    background: COLORREF,
    active_text: COLORREF,
    inactive_text: COLORREF,
    /// What marks the tab of the window that is shown: that window's
    /// border colour (the words' colour where it has no border).
    mark: COLORREF,
    /// How high the tabs are; the window is higher by what lies behind
    /// the program's window.
    bar_height: i32,
    font: HFONT,
    font_height: i32,
    /// The family `font` was made of (empty: Segoe UI).
    font_family: String,
    key: WindowHandle,
    click_queue: Arc<Mutex<Vec<(WindowHandle, usize)>>>,
}

fn stackbar_color((r, g, b): (u8, u8, u8)) -> COLORREF {
    COLORREF((b as u32) << 16 | (g as u32) << 8 | (r as u32))
}

struct BorderInfo {
    border_hwnd: WindowHandle,
    width: i32,
    offset: i32,
    style: BorderStyle,
    active_color: (u8, u8, u8),
    inactive_color: (u8, u8, u8),
    active_alpha: u8,
    inactive_alpha: u8,
    is_focused: bool,
    current_color: (u8, u8, u8),
    current_alpha: u8,
    last_update: Instant, // Track when border was last updated for throttling
    /// Last known good invisible frame insets (left, top, right, bottom).
    /// Refreshed from DWM at border position time (see
    /// `query_frame_insets`); only a fallback for transient DWM failures
    /// during live resize, never a creation-time constant.
    frame_offsets: (i32, i32, i32, i32),
}

impl Clone for BorderInfo {
    fn clone(&self) -> Self {
        Self {
            border_hwnd: self.border_hwnd,
            width: self.width,
            offset: self.offset,
            style: self.style,
            active_color: self.active_color,
            inactive_color: self.inactive_color,
            active_alpha: self.active_alpha,
            inactive_alpha: self.inactive_alpha,
            is_focused: self.is_focused,
            current_color: self.current_color,
            current_alpha: self.current_alpha,
            last_update: Instant::now(), // Reset timestamp on clone
            frame_offsets: self.frame_offsets,
        }
    }
}

impl WindowManager {
    pub fn new() -> Self {
        Self {
            windows: HashMap::new(),
            initial_window_metadata: HashMap::new(),
            preferred_window_sizes: HashMap::new(),
            smallest_window_sizes: RefCell::new(HashMap::new()),
            caption_buttons_removed: RefCell::new(HashMap::new()),
            made_topmost: RefCell::new(Default::default()),
            mark_elevated: true,
            going_out: GoingOut::default(),
            pictures_going: HashMap::new(),
            effects_resting: HashSet::new(),
            coming_into_sight: HashSet::new(),
            first_paint: HashMap::new(),
            overview: OverviewShown::default(),
            overview_leaving: HashSet::new(),
            space_landing: HashSet::new(),
            shown_for_pictures: HashSet::new(),
            canvas_changes: Vec::new(),
            hidden_with_owner: RefCell::new(HashMap::new()),
            hidden_places: RefCell::new(HashMap::new()),
            cut: RefCell::new(HashMap::new()),
            trimmed: RefCell::new(HashMap::new()),
            to_cut: RefCell::new(HashMap::new()),
            plain_frame: RefCell::new(HashSet::new()),
            corners_kept: RefCell::new(HashMap::new()),
            no_outline: RefCell::new(HashSet::new()),
            cut_since: RefCell::new(HashMap::new()),
            border_windows: HashMap::new(),
            border_hwnd_set: HashSet::new(),
            auras: RefCell::new(Default::default()),
            swap_marks: Default::default(),
            insets_kept: RefCell::new(HashMap::new()),
            insets_in_motion: std::cell::Cell::new(false),
            borders_in_motion: HashMap::new(),
            stackbar_windows: HashMap::new(),
            stackbar_hwnd_set: HashSet::new(),
            stackbar_click_queue: Arc::new(Mutex::new(Vec::new())),
            rule_engine: None,
            fullscreen_windows: HashMap::new(),
            filled: RefCell::new(HashMap::new()),
            unzooming: HashMap::new(),
            unzoomed_from: HashMap::new(),
            solid_later: HashMap::new(),
            title_bar_hidden: HashMap::new(),
            window_alphas: HashMap::new(),
            gevrek_layered_windows: HashSet::new(),
            window_border_colors: HashMap::new(),
            window_caption_colors: HashMap::new(),
            window_backdrops: HashMap::new(),
            window_corners: HashMap::new(),
            window_shadows: HashMap::new(),
            animation_scheduler: RuntimeAnimationScheduler::default(),
            exit_restore: HashMap::new(),
            minimise_after_exit: std::collections::HashSet::new(),
            close_checks: HashMap::new(),
            identities: RefCell::new(HashMap::new()),
            stand_ins: Default::default(),
        }
    }

    pub fn new_with_rules(rule_engine: Arc<Mutex<RuleEngine>>) -> Self {
        Self {
            windows: HashMap::new(),
            initial_window_metadata: HashMap::new(),
            preferred_window_sizes: HashMap::new(),
            smallest_window_sizes: RefCell::new(HashMap::new()),
            caption_buttons_removed: RefCell::new(HashMap::new()),
            made_topmost: RefCell::new(Default::default()),
            mark_elevated: true,
            going_out: GoingOut::default(),
            pictures_going: HashMap::new(),
            effects_resting: HashSet::new(),
            coming_into_sight: HashSet::new(),
            first_paint: HashMap::new(),
            overview: OverviewShown::default(),
            overview_leaving: HashSet::new(),
            space_landing: HashSet::new(),
            shown_for_pictures: HashSet::new(),
            canvas_changes: Vec::new(),
            hidden_with_owner: RefCell::new(HashMap::new()),
            hidden_places: RefCell::new(HashMap::new()),
            cut: RefCell::new(HashMap::new()),
            trimmed: RefCell::new(HashMap::new()),
            to_cut: RefCell::new(HashMap::new()),
            plain_frame: RefCell::new(HashSet::new()),
            corners_kept: RefCell::new(HashMap::new()),
            no_outline: RefCell::new(HashSet::new()),
            cut_since: RefCell::new(HashMap::new()),
            border_hwnd_set: HashSet::new(),
            auras: RefCell::new(Default::default()),
            swap_marks: Default::default(),
            insets_kept: RefCell::new(HashMap::new()),
            insets_in_motion: std::cell::Cell::new(false),
            borders_in_motion: HashMap::new(),
            stackbar_windows: HashMap::new(),
            stackbar_hwnd_set: HashSet::new(),
            stackbar_click_queue: Arc::new(Mutex::new(Vec::new())),
            border_windows: HashMap::new(),
            rule_engine: Some(rule_engine),
            fullscreen_windows: HashMap::new(),
            filled: RefCell::new(HashMap::new()),
            unzooming: HashMap::new(),
            unzoomed_from: HashMap::new(),
            solid_later: HashMap::new(),
            title_bar_hidden: HashMap::new(),
            window_alphas: HashMap::new(),
            gevrek_layered_windows: HashSet::new(),
            window_border_colors: HashMap::new(),
            window_caption_colors: HashMap::new(),
            window_backdrops: HashMap::new(),
            window_corners: HashMap::new(),
            window_shadows: HashMap::new(),
            animation_scheduler: RuntimeAnimationScheduler::default(),
            exit_restore: HashMap::new(),
            minimise_after_exit: std::collections::HashSet::new(),
            close_checks: HashMap::new(),
            identities: RefCell::new(HashMap::new()),
            stand_ins: Default::default(),
        }
    }

    pub fn set_animation_profile(&mut self, profile: AnimationProfile) {
        self.animation_scheduler.set_profile(profile);
    }

    pub fn animation_profile(&self) -> &AnimationProfile {
        self.animation_scheduler.profile()
    }

    pub fn active_animation_count(&self) -> usize {
        // (A workspace's windows that are still to be hidden count: the
        // loop comes round at the pace of a frame until they are.)
        self.animation_scheduler.active_count()
            + self.stand_ins.count()
            + self.going_out.waiting.len()
            + self.going_out.leaving.len()
            + self.effects_resting.len()
            + self.first_paint.len()
    }

    pub fn is_animation_event_suppressed(&self, handle: WindowHandle) -> bool {
        self.animation_scheduler
            .is_position_event_suppressed(handle, Instant::now())
    }

    /// Full refresh of window list - clears and re-enumerates all windows
    /// Use sparingly as this is expensive (calls EnumWindows)
    pub fn refresh_window_list(&mut self) -> Result<()> {
        self.windows.clear();

        // SAFETY: the callback runs before the call returns and gets a
        // pointer to `context`, which outlives it.
        unsafe {
            let mut context = EnumContext {
                windows: &mut self.windows,
            };
            EnumWindows(
                Some(enum_windows_proc),
                LPARAM(&mut context as *mut _ as isize),
            )?;
        }
        //commented out to reduce log spam
        //log::debug!("Window enumeration complete: {} windows found", self.windows.len());
        for (handle, info) in &self.windows {
            self.preferred_window_sizes
                .entry(*handle)
                .or_insert((info.width.max(1), info.height.max(1)));
            log::trace!(
                "  Window {}: '{}' at ({}, {}) {}x{}",
                handle.0,
                info.title,
                info.x,
                info.y,
                info.width,
                info.height
            );
        }
        let newly_observed = self
            .windows
            .iter()
            .filter(|(handle, _)| !self.initial_window_metadata.contains_key(handle))
            .map(|(handle, info)| (*handle, info.title.clone()))
            .collect::<Vec<_>>();
        for (handle, title) in newly_observed {
            let class = self.get_window_class(handle);
            self.initial_window_metadata
                .entry(handle)
                .or_insert((title, class));
        }
        Ok(())
    }

    /// Incrementally add a single window to tracking (more efficient than full
    /// refresh). Applies the same admission filter as the startup enumeration.
    pub fn track_window(&mut self, handle: WindowHandle) -> Result<bool> {
        if self.windows.contains_key(&handle) {
            return Ok(false);
        }
        // SAFETY: plain questions about a window that may be gone: Windows
        // answers no for a handle that names none.
        let Some(info) = (unsafe { eligible_window_info(handle.to_hwnd()) }) else {
            return Ok(false);
        };
        self.preferred_window_sizes
            .entry(handle)
            .or_insert((info.width.max(1), info.height.max(1)));
        let initial_title = info.title.clone();
        let initial_class = self.get_window_class(handle);
        self.windows.insert(handle, info);
        self.initial_window_metadata
            .entry(handle)
            .or_insert((initial_title, initial_class));
        log::debug!("Tracked new window: {:?}", handle);
        Ok(true)
    }

    /// Keep the registry current for the one window an event is about.
    /// This replaces the full `EnumWindows` refresh that used to run for
    /// every create/destroy/minimize/restore/title event.
    pub fn apply_window_event(&mut self, event: &crate::dwm::WindowEvent) {
        use crate::dwm::WindowEvent;
        match *event {
            WindowEvent::Created(handle) | WindowEvent::Restored(handle) => {
                if self.windows.contains_key(&handle) {
                    let _ = self.update_window_info(handle);
                } else {
                    let _ = self.track_window(handle);
                }
            }
            WindowEvent::Destroyed(handle) => self.forget_window(handle),
            WindowEvent::Moved(handle, _, _)
            | WindowEvent::Resized(handle, _, _)
            | WindowEvent::Minimized(handle)
            | WindowEvent::DragEnded(handle) => {
                let _ = self.update_window_info(handle);
            }
            WindowEvent::MetadataChanged(handle) => {
                if let Some(info) = self.windows.get_mut(&handle) {
                    // Title only; a window's identity never changes.
                    info.title = read_window_title(handle.to_hwnd());
                } else {
                    // Many apps show a window first and title it later; the
                    // title change is when it becomes eligible.
                    let _ = self.track_window(handle);
                }
            }
            WindowEvent::Unmapped(handle) => {
                if self.is_app_unmap(handle) {
                    // Hidden by its app: no longer a candidate for management.
                    // Identity stays cached; a later show re-admits it.
                    self.windows.remove(&handle);
                }
            }
            // (A fullscreen window is above the panel while it has the
            // keyboard, and among the others while another has it.)
            WindowEvent::Focused(handle) => self.fullscreen_follows_keyboard(handle),
            // A window gevrek maximized that is dragged is maximized no
            // longer: it goes with the pointer, and stays where it is
            // let go (a tiled one goes where a tiled window dropped
            // there goes).
            WindowEvent::DragStarted(handle) => {
                if self.let_go_of_fill(handle).is_some() {
                    self.animation_scheduler.cancel_rect(handle);
                }
            }
        }
    }

    /// True when a hide event means the app hid its own window, as opposed
    /// to a hide the WM made (workspace switch, scratchpad, cloak) or a stale
    /// event for a window that is visible again.
    pub fn is_app_unmap(&self, handle: WindowHandle) -> bool {
        !super::hidden_journal::visibility_changed_by_wm(handle)
            && self.window_exists(handle)
            // SAFETY: a plain question about a window that may be gone.
            && !unsafe { IsWindowVisible(handle.to_hwnd()) }.as_bool()
    }

    /// Register a window as if it had passed the admission filter. Test
    /// windows are never shown, so they would otherwise never be registered.
    #[cfg(any(test, feature = "test-support"))]
    pub fn register_for_tests(&mut self, handle: WindowHandle, title: &str) {
        self.windows.insert(
            handle,
            WindowInfo {
                handle,
                title: title.to_string(),
                x: 0,
                y: 0,
                width: 10,
                height: 10,
                is_visible: true,
                is_minimized: false,
                is_maximized: false,
            },
        );
    }

    /// Drop registry state for a window that is gone.
    fn forget_window(&mut self, handle: WindowHandle) {
        self.windows.remove(&handle);
        self.preferred_window_sizes.remove(&handle);
        self.smallest_window_sizes.borrow_mut().remove(&handle);
        self.initial_window_metadata.remove(&handle);
        self.identities.borrow_mut().remove(&handle);
        self.hidden_places.borrow_mut().remove(&handle);
        self.coming_into_sight.remove(&handle);
        self.first_paint.remove(&handle);
    }

    /// Remove registry entries whose window no longer exists (a destroy
    /// event can be missed). Liveness is `IsWindow`; hidden windows stay.
    pub fn prune_dead_windows(&mut self) -> usize {
        let dead: Vec<WindowHandle> = self
            .windows
            .keys()
            .filter(|handle| !self.window_exists(**handle))
            .copied()
            .collect();
        for handle in &dead {
            self.forget_window(*handle);
            // (Its end was never told: the next window with this handle's
            // value is another window, as after an end that was.)
            if super::hwnd_map::id_for(super::hwnd_map::hwnd_of(handle.0)) == handle.0 {
                super::hwnd_map::retire(super::hwnd_map::hwnd_of(handle.0));
            }
        }
        self.identities
            .borrow_mut()
            // SAFETY: a plain question about a window that may be gone.
            .retain(|handle, _| unsafe { IsWindow(Some(handle.to_hwnd())) }.as_bool());
        dead.len()
    }

    /// Update info for a single tracked window (efficient position/size update)
    pub fn update_window_info(&mut self, handle: WindowHandle) -> Result<bool> {
        // SAFETY: plain questions about a window that may be gone: Windows
        // answers no for a handle that names none.
        unsafe {
            let hwnd = handle.to_hwnd();

            if !IsWindow(Some(hwnd)).as_bool() {
                // Window no longer exists, remove it
                self.windows.remove(&handle);
                self.preferred_window_sizes.remove(&handle);
                self.smallest_window_sizes.borrow_mut().remove(&handle);
                self.initial_window_metadata.remove(&handle);
                return Ok(false);
            }

            if let Some(info) = self.windows.get_mut(&handle) {
                let mut rect = RECT::default();
                if GetWindowRect(hwnd, &mut rect).is_ok() {
                    info.x = rect.left;
                    info.y = rect.top;
                    info.width = rect.right - rect.left;
                    info.height = rect.bottom - rect.top;
                    info.is_minimized = IsIconic(hwnd).as_bool();
                    // (As gevrek maximizes, or as Windows does.)
                    info.is_maximized =
                        self.filled.borrow().contains_key(&handle) || IsZoomed(hwnd).as_bool();
                    info.is_visible = IsWindowVisible(hwnd).as_bool();
                }
                Ok(true)
            } else {
                Ok(false)
            }
        }
    }

    pub fn get_window_info(&self, handle: WindowHandle) -> Option<&WindowInfo> {
        self.windows.get(&handle)
    }

    pub fn get_all_windows(&self) -> Vec<WindowInfo> {
        self.windows.values().cloned().collect()
    }

    pub fn get_active_window(&self) -> Option<WindowHandle> {
        // SAFETY: a plain question.
        unsafe {
            let hwnd = GetForegroundWindow();
            if !hwnd.is_invalid() {
                Some(WindowHandle::from_hwnd(hwnd))
            } else {
                None
            }
        }
    }

    /// Remove a window from tracking (without closing it)
    pub fn untrack_window(&mut self, handle: WindowHandle) {
        self.end_stand_in(handle);
        super::hidden_journal::record_seen(handle);
        let _ = self.restore_native_window_alpha(handle);
        self.caption_buttons_removed.borrow_mut().remove(&handle);
        self.show_owned_windows(handle);
        self.hidden_places.borrow_mut().remove(&handle);
        self.windows.remove(&handle);
        self.preferred_window_sizes.remove(&handle);
        self.smallest_window_sizes.borrow_mut().remove(&handle);
        self.initial_window_metadata.remove(&handle);
        self.fullscreen_windows.remove(&handle);
        self.let_go_of_fill(handle);
        self.unzooming.remove(&handle);
        self.unzoomed_from.remove(&handle);
        self.solid_later.remove(&handle);
        self.window_alphas.remove(&handle);
        self.window_border_colors.remove(&handle);
        self.window_caption_colors.remove(&handle);
        self.window_backdrops.remove(&handle);
        self.window_corners.remove(&handle);
        self.window_shadows.remove(&handle);
    }

    pub fn close_window(&mut self, handle: WindowHandle) -> Result<()> {
        if self.animation_scheduler.is_close_pending(handle) {
            return Ok(());
        }
        // (A window still coming in goes from where it is to be seen.)
        self.end_stand_in(handle);
        let profile = self.animation_scheduler.profile();
        let style = profile.window_exit_style;
        if self
            .animation_scheduler
            .scope_enabled(TransitionScope::Explicit)
            && style != WindowTransitionStyle::None
        {
            let start = self.get_window_rect(handle)?;
            let now = Instant::now();
            let alpha = self.window_alphas.get(&handle).copied().unwrap_or(255);
            let scheduled = match style {
                WindowTransitionStyle::None => false,
                WindowTransitionStyle::Fade => self
                    .animation_scheduler
                    .schedule_exit_opacity(handle, alpha, now),
                WindowTransitionStyle::Slide => {
                    let target = animation_styles::offset_rect(start, start.width / 2, 0);
                    self.animation_scheduler
                        .schedule_exit_rect(handle, start, target, now)
                }
                WindowTransitionStyle::Scale => {
                    let target = animation_styles::centered_scaled_rect(start, 20);
                    self.animation_scheduler
                        .schedule_exit_rect(handle, start, target, now)
                }
            };
            if scheduled {
                self.exit_restore
                    .insert(handle, ExitRestore { rect: start, alpha });
                // (Its border does not stand around what fades away.)
                let _ = self.hide_border(handle);
                return Ok(());
            }
        }
        self.close_window_immediate(handle)
    }

    fn close_window_immediate(&mut self, handle: WindowHandle) -> Result<()> {
        self.end_stand_in(handle);
        self.animation_scheduler.cancel_window(handle);
        // SAFETY: the window may be gone, or another program's: Windows
        // refuses each of these for a handle that names none, and nothing is
        // read or written through the handle here.
        unsafe {
            let hwnd = handle.to_hwnd();
            if IsWindow(Some(hwnd)).as_bool() {
                super::reach::post_close(hwnd)?;
                self.windows.remove(&handle);
                self.preferred_window_sizes.remove(&handle);
                self.smallest_window_sizes.borrow_mut().remove(&handle);
                self.initial_window_metadata.remove(&handle);
                self.window_alphas.remove(&handle);
                self.window_border_colors.remove(&handle);
                self.window_caption_colors.remove(&handle);
                self.window_backdrops.remove(&handle);
                self.window_corners.remove(&handle);
                self.window_shadows.remove(&handle);
            }
        }
        Ok(())
    }

    /// Show every window still in the hidden-window journal, whichever path
    /// hid it (dispatch, graph cloak nodes, scratchpads). Returns how many
    /// live windows were shown.
    pub fn restore_journaled_windows(&mut self) -> usize {
        let mut restored = 0;
        for handle in super::hidden_journal::hidden_handles() {
            let alive = self.window_exists(handle);
            if self.show_window(handle).is_ok() && alive {
                restored += 1;
            }
        }
        restored
    }

    pub fn window_exists(&self, handle: WindowHandle) -> bool {
        // SAFETY: a plain question about a window that may be gone.
        unsafe { IsWindow(Some(handle.to_hwnd())).as_bool() }
    }

    pub fn window_has_title(&self, handle: WindowHandle, title: &str) -> Result<bool> {
        if let Some(info) = self.windows.get(&handle) {
            Ok(info.title.contains(title))
        } else {
            Ok(false)
        }
    }
}

impl Default for WindowManager {
    fn default() -> Self {
        Self::new()
    }
}

/// Context for EnumWindows callback
/// Longest a responsiveness probe may wait for a window's thread.
const RESPONSIVE_PROBE_TIMEOUT_MS: u32 = 40;
/// How long a probe result is reused (animation frames re-check windows
/// many times per second).
const RESPONSIVE_PROBE_TTL: Duration = Duration::from_millis(250);

/// Last probe per window: when, and whether it did not answer.
type ResponsivenessCache = HashMap<isize, (Instant, bool)>;

thread_local! {
    static RESPONSIVENESS: RefCell<ResponsivenessCache> = RefCell::new(HashMap::new());
}

/// True when a call that waits on the window's thread could block the WM:
/// the thread does not answer a probe message within 40 ms.
///
/// `IsHungAppWindow` alone is not enough: Windows reports a window as hung
/// only after ~5 s without response, and a synchronous call made to an app
/// that stops responding inside that window waits until the app recovers,
/// possibly forever. A responsive thread answers the probe in microseconds;
/// results are cached briefly so animation frames do not probe every tick.
fn is_hung(hwnd: HWND) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{
        SendMessageTimeoutW, SMTO_ABORTIFHUNG, SMTO_ERRORONEXIT, WM_NULL,
    };
    // SAFETY: plain questions about a window that may be gone: Windows
    // answers no for a handle that names none.
    unsafe {
        if !IsWindow(Some(hwnd)).as_bool() {
            return false;
        }
        if IsHungAppWindow(hwnd).as_bool() {
            return true;
        }
    }
    // A window of a program with more rights takes no message from this
    // one, the one asked here among them: it would always read as hung.
    // What Windows itself says of it (above) is all there is to know.
    if crate::elevated::window_is_beyond_reach(hwnd.0 as isize) {
        return false;
    }
    let key = hwnd.0 as isize;
    let now = Instant::now();
    let cached = RESPONSIVENESS.with(|cache| {
        cache
            .borrow()
            .get(&key)
            .filter(|(at, _)| now.duration_since(*at) < RESPONSIVE_PROBE_TTL)
            .map(|(_, unresponsive)| *unresponsive)
    });
    if let Some(unresponsive) = cached {
        return unresponsive;
    }
    // SAFETY: a message of nothing, with a time limit: the call comes back
    // whether the window's program answers or not.
    let answered = unsafe {
        SendMessageTimeoutW(
            hwnd,
            WM_NULL,
            WPARAM(0),
            LPARAM(0),
            SMTO_ABORTIFHUNG | SMTO_ERRORONEXIT,
            RESPONSIVE_PROBE_TIMEOUT_MS,
            None,
        )
    }
    .0 != 0;
    // SAFETY: a plain question about a window that may be gone.
    let unresponsive = !answered && unsafe { IsWindow(Some(hwnd)) }.as_bool();
    RESPONSIVENESS.with(|cache| {
        let mut cache = cache.borrow_mut();
        cache.retain(|_, (at, _)| now.duration_since(*at) < RESPONSIVE_PROBE_TTL);
        cache.insert(key, (now, unresponsive));
    });
    if unresponsive {
        log::trace!(
            "Window {:?} is not responding; using non-blocking calls",
            hwnd
        );
    }
    unresponsive
}

/// `SetWindowPos` flags for a managed window: a hung window gets
/// `SWP_ASYNCWINDOWPOS`, so the call is posted instead of blocking the WM loop
/// until the app recovers. Responsive windows stay synchronous, because layout
/// code reads rectangles back right after positioning.
fn nonblocking_swp(hwnd: HWND, flags: SET_WINDOW_POS_FLAGS) -> SET_WINDOW_POS_FLAGS {
    if move_must_be_posted(hwnd) {
        flags | SWP_ASYNCWINDOWPOS
    } else {
        flags
    }
}

/// How long after a move was sent to a window by post the next ones are
/// sent by post as well, when the window is not seen to have carried it
/// out (a program may put its window elsewhere than it was asked to).
const POSTED_MOVE_LIMIT: Duration = Duration::from_secs(2);

/// The last move sent to each window by post that it has not been seen
/// to carry out: its handle, the place asked for (the window's whole
/// rectangle: x, y, width, height), and when.
type PostedMoves = HashMap<isize, ((i32, i32, i32, i32), Instant)>;

thread_local! {
    static POSTED_MOVES: RefCell<PostedMoves> = RefCell::new(HashMap::new());
}

/// A move was sent to this window by post (`SWP_ASYNCWINDOWPOS`).
fn note_posted_move(hwnd: HWND, outer: (i32, i32, i32, i32)) {
    POSTED_MOVES.with(|moves| {
        moves
            .borrow_mut()
            .insert(hwnd.0 as isize, (outer, Instant::now()));
    });
}

/// Whether a move that was sent by post still stands between a window and
/// the next one: it was sent `since` ago, asked for `asked`, and the
/// window is at `now` (`None`: it is gone).
fn posted_move_stands(
    asked: (i32, i32, i32, i32),
    now: Option<(i32, i32, i32, i32)>,
    since: Duration,
) -> bool {
    now.is_some_and(|now| now != asked) && since < POSTED_MOVE_LIMIT
}

/// The windows of one batch: each, its window, and its outer rectangle (x,
/// y, width, height).
type Batch = Vec<(WindowHandle, HWND, i32, i32, i32, i32)>;

/// The longest a batch of moves is waited for.
const BATCH_LIMIT: Duration = Duration::from_secs(1);

/// A batch on its way to the thread that carries it out, and where that
/// says how it went.
struct BatchAsked {
    batch: Batch,
    done: std::sync::mpsc::Sender<std::result::Result<(), Option<usize>>>,
}
// SAFETY: a window's handle is a number that means the same to every
// thread; nothing is read through it.
unsafe impl Send for BatchAsked {}

thread_local! {
    /// The thread that carries out this one's batches.
    static MOVER: RefCell<Option<std::sync::mpsc::Sender<BatchAsked>>> =
        const { RefCell::new(None) };
}

/// Whether the next move of this window has to be sent by post: the
/// window does not answer, or a move sent to it by post before may still
/// lie in its queue.
///
/// A move sent by post is carried out when the window's program gets to
/// it; one sent the plain way is carried out before every posted one that
/// still waits, however much later it was sent. A window of a program
/// that was busy for a moment, sent its first place by post and its next
/// ones the plain way, took the later places first and the first place
/// last, and stayed there: where its workspace's way in began, beside the
/// display. So the moves of one window are all sent the same way until
/// the posted one has been carried out: posted ones keep their order.
fn move_must_be_posted(hwnd: HWND) -> bool {
    if is_hung(hwnd) {
        return true;
    }
    let key = hwnd.0 as isize;
    let Some((asked, at)) = POSTED_MOVES.with(|moves| moves.borrow().get(&key).copied()) else {
        return false;
    };
    let mut rect = RECT::default();
    // SAFETY: plain questions about a window that may be gone.
    let now = unsafe {
        (IsWindow(Some(hwnd)).as_bool() && GetWindowRect(hwnd, &mut rect).is_ok()).then(|| {
            (
                rect.left,
                rect.top,
                rect.right - rect.left,
                rect.bottom - rect.top,
            )
        })
    };
    if posted_move_stands(asked, now, at.elapsed()) {
        return true;
    }
    POSTED_MOVES.with(|moves| moves.borrow_mut().remove(&key));
    false
}

/// Whether the system draws a window's frame, and with it the window's
/// shadow and its title bar.
fn set_frame_rendering(hwnd: HWND, policy: ShadowPolicy) -> bool {
    let policy = match policy {
        ShadowPolicy::Default => DWMNCRP_USEWINDOWSTYLE,
        ShadowPolicy::Disabled => DWMNCRP_DISABLED,
        ShadowPolicy::Enabled => DWMNCRP_ENABLED,
    };
    // SAFETY: a value of the kind the attribute takes, and its size. A
    // window that is gone takes none.
    unsafe {
        super::reach::dwm_set_window_attribute(
            hwnd,
            DWMWA_NCRENDERING_POLICY,
            &policy as *const _ as *const core::ffi::c_void,
            std::mem::size_of_val(&policy) as u32,
        )
        .is_ok()
    }
}

/// How a minimized window is brought back. Without the keyboard
/// (`SW_SHOWNOACTIVATE`), except one that was maximized before it was
/// minimized: that way of showing would bring it back at its plain size,
/// and Windows has no way to bring a window back maximized that leaves
/// the keyboard where it is.
fn restore_command(to_maximized: bool) -> SHOW_WINDOW_CMD {
    if to_maximized {
        SW_RESTORE
    } else {
        SW_SHOWNOACTIVATE
    }
}

/// `ShowWindow` that never blocks on a hung window. Kept synchronous for
/// responsive windows: a posted restore/maximize would be processed after the
/// layout's (sent) positioning and undo it.
fn show_window_nonblocking(hwnd: HWND, command: SHOW_WINDOW_CMD) {
    if is_hung(hwnd) {
        super::reach::show_window_async(hwnd, command);
    } else {
        super::reach::show_window(hwnd, command);
    }
}

struct EnumContext<'a> {
    windows: &'a mut HashMap<WindowHandle, WindowInfo>,
}

/// The window that takes the keyboard when `hwnd` is to have it: `hwnd`
/// itself, or, where it is disabled because a dialog of its own waits for
/// an answer, that dialog.
fn window_to_activate(hwnd: HWND) -> HWND {
    use windows::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;
    // SAFETY: plain questions about windows that may be gone meanwhile.
    unsafe {
        if IsWindowEnabled(hwnd).as_bool() {
            return hwnd;
        }
        let popup = GetLastActivePopup(hwnd);
        if popup.is_invalid() || popup == hwnd || !IsWindow(Some(popup)).as_bool() {
            return hwnd;
        }
        popup
    }
}

/// How far up from a window its owners are followed (a dialog's own
/// dialog's dialog): enough for any program, and an end to a ring of
/// owners should Windows ever hand one out.
const OWNER_DEPTH: usize = 8;

/// Whether a window of this class that belongs to another is hidden and
/// shown with it. None of gevrek's own is, and not the window a console
/// keeps for the programs that run in a terminal.
///
/// Every tab of Windows Terminal has such a window (nothing of it is
/// seen), and the console tells the terminal when it is hidden or shown:
/// the terminal then minimizes itself, or comes back. Hidden with its
/// terminal as a workspace went, each terminal of that workspace
/// minimized itself a moment later, and Windows gave the keyboard to
/// another window each time: the focus went to and fro on the workspace
/// that had come.
fn goes_with_its_owner(class: &str) -> bool {
    !class.starts_with("Gevrek_") && class != "PseudoConsoleWindow"
}

/// The top-level windows on the screen that belong to `owner`, directly or
/// through one another, lowest first. None of gevrek's own.
fn owned_windows_on_screen(owner: HWND) -> Vec<HWND> {
    struct Search {
        owner: HWND,
        found: Vec<HWND>,
    }
    /// # Safety
    /// Called by Windows alone, from inside the call that was given it, with
    /// the number given beside it: the address of a `Search` that outlives
    /// that call and is reached through nothing else meanwhile.
    unsafe extern "system" fn each(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let search = &mut *(lparam.0 as *mut Search);
        // (Most windows belong to none: one question and on to the next.)
        let Some(mut above) = GetWindow(hwnd, GW_OWNER)
            .ok()
            .filter(|above| !above.is_invalid())
        else {
            return true.into();
        };
        if hwnd == search.owner || !IsWindowVisible(hwnd).as_bool() {
            return true.into();
        }
        for _ in 0..OWNER_DEPTH {
            if above == search.owner {
                if goes_with_its_owner(&class_of(hwnd)) {
                    search.found.push(hwnd);
                }
                break;
            }
            match GetWindow(above, GW_OWNER) {
                Ok(next) if !next.is_invalid() => above = next,
                _ => break,
            }
        }
        true.into()
    }
    let mut search = Search {
        owner,
        found: Vec::new(),
    };
    // SAFETY: the callback runs before the call returns and gets a pointer
    // to `search`, which outlives it.
    unsafe {
        if !IsWindow(Some(owner)).as_bool() {
            return Vec::new();
        }
        let _ = EnumWindows(Some(each), LPARAM(&mut search as *mut Search as isize));
    }
    // (EnumWindows goes from the top down.)
    search.found.reverse();
    search.found
}

/// The windows above a window in its chain of owners, nearest first.
fn owners_of(window: HWND) -> Vec<HWND> {
    let mut owners = Vec::new();
    let mut above = window;
    for _ in 0..OWNER_DEPTH {
        // SAFETY: a plain question; a window that is gone has no owner.
        match unsafe { GetWindow(above, GW_OWNER) } {
            Ok(next) if !next.is_invalid() && next != window && !owners.contains(&next) => {
                owners.push(next);
                above = next;
            }
            _ => break,
        }
    }
    owners
}

/// Every top-level window made by the part of its program that made
/// `window` (its thread), shown or not. None for the program that is the
/// desktop itself.
fn thread_windows(window: HWND) -> Vec<HWND> {
    /// # Safety
    /// Called by Windows alone, from inside the call that was given it, with
    /// the number given beside it: the address of a `Vec<HWND>` that outlives
    /// that call and is reached through nothing else meanwhile.
    unsafe extern "system" fn each(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let found = &mut *(lparam.0 as *mut Vec<HWND>);
        found.push(hwnd);
        true.into()
    }
    let mut found: Vec<HWND> = Vec::new();
    // SAFETY: the callback runs before the call returns and gets a pointer
    // to `found`, which outlives it; the rest are plain questions.
    unsafe {
        let thread = GetWindowThreadProcessId(window, None);
        let shell = GetShellWindow();
        if thread == 0 || (!shell.is_invalid() && GetWindowThreadProcessId(shell, None) == thread) {
            return Vec::new();
        }
        let _ = EnumThreadWindows(
            thread,
            Some(each),
            LPARAM(&mut found as *mut Vec<HWND> as isize),
        );
    }
    found
}

/// What is known of the windows of gevrek's that the program of a window
/// has (those made by the same part of it).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Program {
    /// One of them is not hidden by gevrek: the program is on the screen.
    in_sight: bool,
    /// One that gevrek has hidden.
    hidden: Option<WindowHandle>,
}

/// A window that was shown just now, as far as it matters for whether it
/// is hidden with something gevrek has hidden (`hide_late_arrival`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct LateArrival {
    /// gevrek has it as hidden already (it was hidden with its owner a
    /// moment ago, and this is word of an earlier showing).
    already_hidden: bool,
    /// One of gevrek's own, or of the classes menus and tooltips are made
    /// of: gone in a moment by itself, and often kept and shown again by
    /// its program, so that one hidden now would come back as a tooltip
    /// of long ago.
    passes_in_a_moment: bool,
    /// A window gevrek has in a workspace or is about to (the engine says
    /// where it goes: `join_parent_out_of_sight`).
    gevreks_own: bool,
    kind: crate::window_kind::Kind,
    /// It has a size.
    sized: bool,
}

impl LateArrival {
    /// The window it is hidden with, if any. `owners` are the windows
    /// above it, nearest first, each with whether gevrek has it hidden;
    /// `program` is asked only where the window belongs to none.
    ///
    /// What belongs to a window goes with that window: hidden where the
    /// nearest window above it that gevrek has hidden is found, whatever
    /// else of the program is in sight (a dialog of the editor that is put
    /// away, while another window of the same program is worked in). A
    /// window that was shown again with its owner a moment ago is not
    /// touched: its owner is not hidden. What belongs to no window (a
    /// notification the program draws itself) goes only when the program
    /// has a window gevrek has hidden and none in sight.
    fn goes_with(
        &self,
        owners: &[(WindowHandle, bool)],
        program: impl FnOnce() -> Program,
    ) -> Option<WindowHandle> {
        use crate::window_kind::Kind;
        if self.already_hidden || self.passes_in_a_moment || self.gevreks_own {
            return None;
        }
        if !owners.is_empty() {
            return owners
                .iter()
                .find(|(_, hidden)| *hidden)
                .map(|(owner, _)| *owner);
        }
        if self.kind != Kind::Passing || !self.sized {
            return None;
        }
        let program = program();
        if program.in_sight {
            return None;
        }
        program.hidden
    }
}

/// The window to put another right below, going down `order` (each
/// window, whether it is one of those to lie under, whether it is kept
/// above all others): the lowest of those to lie under that is kept as the
/// moved one is. A window put right below one kept above all others is
/// kept so itself, and stayed so after gevrek was gone; one that is not
/// lies under all those anyway.
fn lowest_of_its_band<T: Copy>(order: &[(T, bool, bool)], moved_topmost: bool) -> Option<T> {
    order
        .iter()
        .rev()
        .find(|(_, counted, topmost)| *counted && *topmost == moved_topmost)
        .map(|(window, _, _)| *window)
}

#[cfg(test)]
mod band_tests {
    use super::lowest_of_its_band;

    #[test]
    fn a_window_is_never_put_right_below_one_kept_above_all_others() {
        // From the top: a picture-in-picture kept on top, a dialog, the
        // focused tiled window's neighbours.
        let order = [
            (1, true, true),
            (2, true, false),
            (3, false, false),
            (4, true, false),
        ];
        assert_eq!(lowest_of_its_band(&order, false), Some(4));
        // Only windows kept on top float there: nothing to do, the tiled
        // window lies under them already.
        let order = [(1, true, true), (2, false, false), (5, true, true)];
        assert_eq!(lowest_of_its_band(&order, false), None);
        // One kept on top itself goes among those.
        assert_eq!(lowest_of_its_band(&order, true), Some(5));
        assert_eq!(lowest_of_its_band::<i32>(&[], false), None);
    }
}

/// What a program shows beside its windows that belongs to none of them
/// and is no window to gevrek (`window_kind::Kind::Passing`): a
/// notification it draws itself, a menu, a window it keeps for its own
/// ends. Only those made by the same part of the program as `window` (its
/// thread: Windows' own taskbar and desktop are made by another part of
/// the program that shows the folders), and only when `in_sight` says of
/// no other window made by it that it is a window of gevrek's still to be
/// seen: then the program has left the screen, and these go with it.
///
/// Not what is made of the classes of the system's menus and tooltips
/// (`window_kind::is_a_popups_class`): such a window is gone in a moment
/// by itself, and many programs keep theirs and only hide it, so that one
/// shown again later would be a tooltip of long ago.
fn companions_on_screen(window: HWND, in_sight: impl Fn(HWND) -> bool) -> Vec<HWND> {
    struct Search {
        window: HWND,
        others: Vec<HWND>,
    }
    /// # Safety
    /// Called by Windows alone, from inside the call that was given it, with
    /// the number given beside it: the address of a `Search` that outlives
    /// that call and is reached through nothing else meanwhile.
    unsafe extern "system" fn each(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let search = &mut *(lparam.0 as *mut Search);
        if hwnd != search.window && IsWindowVisible(hwnd).as_bool() {
            search.others.push(hwnd);
        }
        true.into()
    }
    let mut search = Search {
        window,
        others: Vec::new(),
    };
    // SAFETY: the callback runs before the call returns and gets a pointer
    // to `search`, which outlives it; the rest are plain questions about
    // windows that may be gone.
    unsafe {
        if !IsWindow(Some(window)).as_bool() {
            return Vec::new();
        }
        let thread = GetWindowThreadProcessId(window, None);
        // (Nothing of the program that is the desktop itself.)
        let shell = GetShellWindow();
        if thread == 0 || (!shell.is_invalid() && GetWindowThreadProcessId(shell, None) == thread) {
            return Vec::new();
        }
        let _ = EnumThreadWindows(
            thread,
            Some(each),
            LPARAM(&mut search as *mut Search as isize),
        );
    }
    if search.others.iter().any(|other| in_sight(*other)) {
        return Vec::new();
    }
    search
        .others
        .into_iter()
        .filter(|hwnd| {
            // SAFETY: plain questions about a window that may be gone.
            let (owned, sized) = unsafe {
                let mut rect = RECT::default();
                (
                    GetWindow(*hwnd, GW_OWNER).is_ok_and(|owner| !owner.is_invalid()),
                    GetWindowRect(*hwnd, &mut rect).is_ok()
                        && rect.right > rect.left
                        && rect.bottom > rect.top,
                )
            };
            let class = class_of(*hwnd);
            // (What belongs to a window goes with that window.)
            !owned
                && sized
                && !class.starts_with("Gevrek_")
                && !crate::window_kind::is_a_popups_class(&class)
                && crate::window_kind::of_window(hwnd.0 as isize)
                    == crate::window_kind::Kind::Passing
        })
        .collect()
}

/// Whether the panel of this instance's shell (`gevrek-shell`) is on the
/// screen. Its surfaces are left out of everything the window manager
/// lists (their class begins with `Gevrek_`), so it is looked for by its
/// class: `Gevrek_Shell_` and the surface's name
/// (`gevrek_shellkit::win::place::class_of`), which has the instance in it.
pub fn shell_panel_is_shown() -> bool {
    let class: Vec<u16> = format!(
        "Gevrek_Shell_{}",
        gevrek_model::paths::panel_surface(&gevrek_model::paths::instance())
    )
    .encode_utf16()
    .chain(std::iter::once(0))
    .collect();
    // SAFETY: plain calls on a window this test made.
    unsafe {
        let mut after = HWND::default();
        // One for each display; any that is shown counts.
        while let Ok(found) = FindWindowExW(
            None,
            Some(after),
            windows::core::PCWSTR(class.as_ptr()),
            None,
        ) {
            if found.is_invalid() {
                break;
            }
            if IsWindowVisible(found).as_bool() {
                return true;
            }
            after = found;
        }
    }
    false
}

/// Top-level frame class of UWP apps.
const UWP_FRAME_CLASS: &str = "ApplicationFrameWindow";

/// Process id of the app hosted by a UWP frame: the owner of its CoreWindow
/// child, when that is a different process than the frame host.
fn uwp_app_pid(frame: HWND) -> Option<u32> {
    // SAFETY: plain calls on a window this test made.
    let core = unsafe {
        FindWindowExW(
            Some(frame),
            None,
            windows::core::w!("Windows.UI.Core.CoreWindow"),
            None,
        )
    }
    .ok()
    .filter(|core| !core.is_invalid())?;
    let mut frame_pid = 0;
    let mut app_pid = 0;
    // SAFETY: plain calls on a window this test made.
    unsafe {
        GetWindowThreadProcessId(frame, Some(&mut frame_pid));
        GetWindowThreadProcessId(core, Some(&mut app_pid));
    }
    (app_pid != 0 && app_pid != frame_pid).then_some(app_pid)
}

/// Window title, read live. For another process's window this reads the
/// stored caption without sending it a message, so it cannot block.
fn read_window_title(hwnd: HWND) -> String {
    let mut buf: [u16; 512] = [0; 512];
    // SAFETY: plain calls on a window this test made.
    let len = unsafe { GetWindowTextW(hwnd, &mut buf) };
    String::from_utf16_lossy(&buf[..len.max(0) as usize])
}

/// Full executable path of a process (empty when access is denied).
fn process_image_path(pid: u32) -> String {
    use windows::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
        PROCESS_QUERY_LIMITED_INFORMATION,
    };
    // SAFETY: plain calls on a window this test made.
    unsafe {
        let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return String::new();
        };
        let mut path_buf: [u16; 1024] = [0; 1024];
        let mut size = path_buf.len() as u32;
        let path = if QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            windows::core::PWSTR(path_buf.as_mut_ptr()),
            &mut size,
        )
        .is_ok()
        {
            String::from_utf16_lossy(&path_buf[..size as usize])
        } else {
            String::new()
        };
        let _ = windows::Win32::Foundation::CloseHandle(process);
        path
    }
}

impl WindowManager {
    /// Rule-matching facts for a window: cached identity plus cheap live
    /// state. `None` only for a window that is gone.
    ///
    /// None of it is asked of the window's program (Windows keeps all of
    /// it itself), so it is read of a window whose program does not
    /// answer at the moment too. It used not to be: such a window had no
    /// facts, no rule spoke of it, and it was taken for a program's own
    /// window. A program is busy for a moment just when it opens a menu:
    /// the menu was then given a tile's place and a border.
    pub fn rule_window_info(&self, handle: WindowHandle) -> Option<RuleWindowInfo> {
        let hwnd = handle.to_hwnd();
        // SAFETY: a plain question.
        if !unsafe { IsWindow(Some(hwnd)) }.as_bool() {
            return None;
        }
        let identity = self.window_identity(handle);
        let exe = identity
            .path
            .rsplit('\\')
            .next()
            .unwrap_or_default()
            .to_string();
        // SAFETY: plain calls on a window this test made.
        unsafe {
            let parent = GetParent(hwnd);
            let has_parent = parent.is_ok_and(|parent| !parent.is_invalid());
            let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE);
            const WS_EX_TOOLWINDOW: i32 = 0x00000080;
            const WS_EX_NOACTIVATE: i32 = 0x08000000;
            const WS_EX_LAYERED: i32 = 0x00080000;
            let owner = GetWindow(hwnd, GW_OWNER);
            let has_owner = owner.is_ok_and(|owner| !owner.is_invalid());
            let mut cloaked: u32 = 0;
            let is_cloaked = DwmGetWindowAttribute(
                hwnd,
                DWMWINDOWATTRIBUTE(14), // DWMWA_CLOAKED
                &mut cloaked as *mut _ as *mut _,
                std::mem::size_of::<u32>() as u32,
            )
            .is_ok()
                && cloaked != 0
                // (Not one gevrek keeps from sight until it is placed.)
                && !super::veil::holds(hwnd);

            Some(RuleWindowInfo {
                handle,
                title: read_window_title(hwnd),
                class: identity.class,
                app_id: gevrek_engine::contract::app_id_of_exe(&exe),
                exe,
                path: identity.path,
                has_parent,
                is_visible: IsWindowVisible(hwnd).as_bool(),
                is_tool_window: (ex_style & WS_EX_TOOLWINDOW) != 0,
                is_noactivate: (ex_style & WS_EX_NOACTIVATE) != 0,
                has_owner,
                is_cloaked,
                is_layered: (ex_style & WS_EX_LAYERED) != 0,
                is_shared: false,
                tags: BTreeSet::new(),
                workspace: None,
                workspace_index: None,
            })
        }
    }
}

/// # Safety
/// Called by Windows alone, from inside the call that was given it, with the
/// number given beside it: the address of a `EnumContext` that outlives that
/// call and is reached through nothing else meanwhile.
unsafe extern "system" fn enum_windows_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let context = &mut *(lparam.0 as *mut EnumContext);
    if let Some(info) = eligible_window_info(hwnd) {
        if info.is_minimized {
            log::debug!(
                "Found minimized window: '{}' ({:?})",
                info.title,
                info.handle
            );
        }
        context.windows.insert(info.handle, info);
    }
    true.into()
}

/// The registry's admission filter, shared by the startup enumeration and
/// incremental tracking so both agree on which windows are tracked.
/// Minimized windows are included (so they can be restored); invisible,
/// tool, no-activate, cloaked, owned, untitled, and Gevrek windows are not.
///
/// # Safety
/// Nothing is asked of who calls: plain calls about a window that may be
/// gone.
unsafe fn eligible_window_info(hwnd: HWND) -> Option<WindowInfo> {
    // CRITICAL: Skip our own border windows FIRST (before any other checks)
    {
        if class_of(hwnd).starts_with("Gevrek_") {
            return None; // Skip all Gevrek windows
        }
    }

    // Skip invisible windows (but NOT minimized windows - we want to restore those)
    // IsIconic returns true for minimized windows, IsWindowVisible returns false for them
    // We want to include minimized windows so we can restore them
    let is_minimized = IsIconic(hwnd).as_bool();
    if !IsWindowVisible(hwnd).as_bool() && !is_minimized {
        return None;
    }

    // Skip windows with WS_EX_TOOLWINDOW or WS_EX_NOACTIVATE (toolbars, tooltips, etc.)
    let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE);
    const WS_EX_TOOLWINDOW: i32 = 0x00000080;
    const WS_EX_NOACTIVATE: i32 = 0x08000000;
    if (ex_style & WS_EX_TOOLWINDOW) != 0 || (ex_style & WS_EX_NOACTIVATE) != 0 {
        return None;
    }

    // Skip cloaked windows (windows on other virtual desktops)
    let mut cloaked: u32 = 0;
    let is_cloaked = DwmGetWindowAttribute(
        hwnd,
        DWMWINDOWATTRIBUTE(14), // DWMWA_CLOAKED
        &mut cloaked as *mut _ as *mut _,
        std::mem::size_of::<u32>() as u32,
    )
    .is_ok()
        && cloaked != 0
        // (Not one gevrek keeps from sight until it is placed: `veil`.)
        && !super::veil::holds(hwnd);
    if is_cloaked {
        return None;
    }

    // Skip windows with owners (dialog boxes, popups that shouldn't be tiled separately)
    let owner = GetWindow(hwnd, GW_OWNER);
    if owner.is_ok() && !owner.unwrap().is_invalid() {
        return None;
    }

    // Skip windows with no title (system windows, etc.)
    let mut text_len = GetWindowTextLengthW(hwnd);
    if text_len == 0 {
        return None;
    }

    text_len += 1;
    let mut text: Vec<u16> = vec![0; text_len as usize];
    GetWindowTextW(hwnd, &mut text);

    let title = String::from_utf16_lossy(&text)
        .trim_end_matches('\0')
        .to_string();

    // Skip windows with very short titles (likely system windows)
    if title.len() < 2 {
        return None;
    }

    let mut rect = RECT::default();
    let _ = GetWindowRect(hwnd, &mut rect);

    // Skip windows with zero or negative size (but NOT minimized windows)
    // Minimized windows often have weird rect values, so we skip this check for them
    let width = rect.right - rect.left;
    let height = rect.bottom - rect.top;
    if !is_minimized && (width <= 0 || height <= 0) {
        return None;
    }

    let handle = WindowHandle::from_hwnd(hwnd);

    Some(WindowInfo {
        handle,
        title,
        x: rect.left,
        y: rect.top,
        width: if is_minimized { 800 } else { width }, // Use default size for minimized
        height: if is_minimized { 600 } else { height },
        is_visible: !is_minimized, // Minimized windows are not visible
        is_minimized,              // Use the actual minimized state
        is_maximized: IsZoomed(hwnd).as_bool(),
    })
}

/// What a strip's window keeps, for whoever is not its procedure. None
/// unless the window is a strip of this thread: the number kept in a
/// window is taken for an address only where this thread put it there
/// (a strip that went, and whose handle names another window by now, is
/// of another class or another thread).
fn stackbar_data_of(hwnd: HWND) -> Option<*mut StackbarWndData> {
    // SAFETY: plain questions about a window that may be gone; nothing
    // is read through what the window keeps.
    unsafe {
        let own_thread = GetWindowThreadProcessId(hwnd, None)
            == windows::Win32::System::Threading::GetCurrentThreadId();
        if !own_thread || class_of(hwnd) != "Gevrek_Stackbar" {
            return None;
        }
        let data = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut StackbarWndData;
        (!data.is_null()).then_some(data)
    }
}

#[cfg(test)]
mod restore_tests {
    use super::{goes_with_its_owner, restore_command};
    use windows::Win32::UI::WindowsAndMessaging::{SW_RESTORE, SW_SHOWNOACTIVATE};

    #[test]
    fn a_minimized_window_is_brought_back_without_the_keyboard() {
        assert_eq!(restore_command(false), SW_SHOWNOACTIVATE);
    }

    #[test]
    fn the_window_a_console_keeps_is_not_hidden_with_its_terminal() {
        assert!(!goes_with_its_owner("PseudoConsoleWindow"));
        assert!(!goes_with_its_owner("Gevrek_Border"));
        assert!(
            goes_with_its_owner("#32770"),
            "a dialog goes with its window"
        );
    }

    #[test]
    fn one_that_was_maximized_comes_back_maximized() {
        assert_eq!(restore_command(true), SW_RESTORE);
    }
}

#[cfg(test)]
mod title_bar_tests {
    use super::{WindowHandle, WindowManager};

    #[test]
    fn invalid_windows_fail_without_leaking_hidden_state() {
        let mut window_manager = WindowManager::new();
        let handle = WindowHandle(0x5EAD);

        assert!(window_manager.toggle_title_bar(handle).is_err());
        assert!(window_manager.set_title_bar_visible(handle, false).is_err());
        assert!(window_manager.set_title_bar_visible(handle, true).is_err());
        assert!(!window_manager.is_title_bar_hidden(handle));
    }
}

#[cfg(test)]
mod desktop_band_tests {
    use super::desktop_band_class;

    /// A tiled window put below the floating ones is never put below
    /// these: below them the desktop covers it.
    #[test]
    fn the_desktop_begins_at_explorer_or_at_a_surface_of_the_shell() {
        for class in [
            "Progman",
            "WorkerW",
            "Gevrek_Shell_gevrek-zones",
            "Gevrek_Shell_gevrek-zones.dev",
        ] {
            assert!(desktop_band_class(class), "{class}");
        }
        for class in [
            "Chrome_WidgetWin_1",
            "Gevrek_ShellPopup_gevrek-zones",
            "Gevrek_ShellHint_gevrek-zones",
            "Gevrek_ShellBackdrop_gevrek-zones",
            "Gevrek_Border",
            "Shell_TrayWnd",
        ] {
            assert!(!desktop_band_class(class), "{class}");
        }
    }
}

#[cfg(test)]
mod late_arrival_tests;

#[cfg(test)]
mod alpha_compatibility_tests;

#[cfg(test)]
mod border_geometry_tests;

#[cfg(test)]
mod stackbar_geometry_tests;

#[cfg(test)]
mod exit_animation_tests;

#[cfg(test)]
mod registry_tests;

#[cfg(test)]
mod unresponsive_window_tests;
