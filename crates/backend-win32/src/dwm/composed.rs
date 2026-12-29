//! Borders and glows handed to the compositor as pictures (DirectComposition).
//!
//! A border used to be painted with GDI into a window cut to a ring, and a
//! glow drawn as large as its window: each change of size painted all of
//! it again. Here the picture of a border or a glow is made once, no larger
//! than its corners, and the compositor lays it around the window in eight
//! parts: four corners as they are, and four edges stretched between them.
//! A change of size moves and stretches the parts; nothing is drawn.
//!
//! What is not the same all along an edge (a gradient, dashes) cannot be
//! stretched: it is one picture as large as its window, as before.
//!
//! The windows stay what they were, one behind each program's window, so
//! that what overlaps what is still Windows' own matter. They are made
//! without a surface of their own (`WS_EX_NOREDIRECTIONBITMAP`), which is
//! also how a window that is drawn here is told from one that is not.
//!
//! Where there is no device to draw with, or `GEVREK_GDI_BORDERS` is set
//! when gevrek starts, everything is drawn the way it was.

use gevrek_engine::decoration_render::{DecorationSpec, Prepared};
use gevrek_model::graph::BorderStyle;
use std::cell::RefCell;
use std::collections::HashMap;
use std::mem::ManuallyDrop;
use std::time::{Duration, Instant};
use windows::core::{Interface, Result};
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Foundation::{HMODULE, HWND, POINT, RECT};
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE, D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP,
};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM,
};
use windows::Win32::Graphics::Dxgi::{IDXGIAdapter, IDXGIDevice};
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowLongW, GWL_EXSTYLE, WINDOW_EX_STYLE, WS_EX_NOREDIRECTIONBITMAP,
};

/// How long after a device could not be made another is tried for.
const TRY_AGAIN: Duration = Duration::from_secs(5);
/// How often it is asked whether the device is still there.
const LOOK_AFTER: Duration = Duration::from_secs(1);
/// The part between the corners of a picture that is stretched, in pixels.
/// (Only the middle one is shown: its neighbours are its like.)
const BETWEEN: i32 = 3;
/// How round a rounded border is outside, in pixels.
const ROUND: f32 = 8.0;

/// Pixels, row after row from the top, `0xAARRGGBB`, premultiplied.
#[derive(Debug, Clone, PartialEq)]
struct Picture {
    width: i32,
    height: i32,
    pixels: Vec<u32>,
}

/// What a window shows, as far as its picture goes.
#[derive(Debug, Clone, PartialEq)]
enum Look {
    Ring {
        thickness: i32,
        style: BorderStyle,
        tone: Tone,
        /// The size, where the picture is as large as the window.
        whole: Option<(i32, i32)>,
    },
    /// Around a frame of no size in particular (its size here is 0).
    Around(Box<DecorationSpec>),
    /// A picture whoever shows it keeps account of.
    Given { width: i32, height: i32 },
}

/// The colour and strength of a plain border.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct Tone {
    color: (u8, u8, u8),
    alpha: u8,
}

struct Shown {
    look: Look,
    surface: IDCompositionSurface,
    /// How far the corners reach, for a picture that is laid in parts.
    corner: Option<i32>,
    parts: Vec<IDCompositionVisual2>,
    size: (i32, i32),
}

/// What is drawn into one window.
struct Canvas {
    root: IDCompositionVisual2,
    /// (Held: the window shows nothing without it.)
    _target: IDCompositionTarget,
    shown: Option<Shown>,
}

struct Device {
    d3d: ID3D11Device,
    context: ID3D11DeviceContext,
    composition: IDCompositionDesktopDevice,
}

#[derive(Default)]
struct State {
    device: Option<Device>,
    failed: Option<Instant>,
    looked: Option<Instant>,
    canvases: HashMap<isize, Canvas>,
    tones: HashMap<isize, Tone>,
    held: u32,
    dirty: bool,
    /// The device went away, and what it drew is to be drawn again.
    lost: bool,
    /// Counts the devices: a picture shown with another one is gone.
    generation: u64,
}

thread_local! {
    /// The windows drawn here are one thread's, and so is this. (Never let
    /// go of: a thread's last breath is no time to take a device down in,
    /// and the system does it when the program ends.)
    static STATE: ManuallyDrop<RefCell<State>> = ManuallyDrop::new(RefCell::default());
}

fn with<T>(what: impl FnOnce(&mut State) -> T) -> Option<T> {
    STATE.with(|state| {
        state
            .try_borrow_mut()
            .ok()
            .map(|mut state| what(&mut state))
    })
}

fn wanted() -> bool {
    static WANTED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *WANTED.get_or_init(|| std::env::var_os("GEVREK_GDI_BORDERS").is_none())
}

impl Device {
    fn new() -> Result<Self> {
        Self::of_kind(D3D_DRIVER_TYPE_HARDWARE).or_else(|error| {
            log::debug!("No graphics card to draw borders with ({error}); drawn without");
            Self::of_kind(D3D_DRIVER_TYPE_WARP)
        })
    }

    fn of_kind(kind: D3D_DRIVER_TYPE) -> Result<Self> {
        let (mut d3d, mut context) = (None, None);
        // SAFETY: the two places are ours and outlive the call; what is
        // written into them is held from then on.
        unsafe {
            D3D11CreateDevice(
                None::<&IDXGIAdapter>,
                kind,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut d3d),
                None,
                Some(&mut context),
            )?;
            let nothing = || windows::core::Error::from(windows::Win32::Foundation::E_FAIL);
            let d3d: ID3D11Device = d3d.ok_or_else(nothing)?;
            let context = context.ok_or_else(nothing)?;
            let composition = DCompositionCreateDevice2(&d3d.cast::<IDXGIDevice>()?)?;
            Ok(Self {
                d3d,
                context,
                composition,
            })
        }
    }

    fn surface(&self, picture: &Picture) -> Result<IDCompositionSurface> {
        // SAFETY: a surface of this device's, drawn whole before it is shown.
        let surface = unsafe {
            self.composition.CreateSurface(
                picture.width as u32,
                picture.height as u32,
                DXGI_FORMAT_B8G8R8A8_UNORM,
                DXGI_ALPHA_MODE_PREMULTIPLIED,
            )?
        };
        let all = (0, 0, picture.width, picture.height);
        self.draw(&surface, &picture.pixels, picture.width, all)?;
        Ok(surface)
    }

    /// Put the part `(x, y, width, height)` of a picture `stride` pixels
    /// wide into its place in `surface`.
    fn draw(
        &self,
        surface: &IDCompositionSurface,
        pixels: &[u32],
        stride: i32,
        (x, y, width, height): (i32, i32, i32, i32),
    ) -> Result<()> {
        let inside = x >= 0 && y >= 0 && width > 0 && height > 0 && x + width <= stride;
        let first = y as usize * stride as usize + x as usize;
        let last = (y + height - 1) as usize * stride as usize + (x + width) as usize;
        if !inside || last > pixels.len() {
            return Ok(());
        }
        let part = RECT {
            left: x,
            top: y,
            right: x + width,
            bottom: y + height,
        };
        let mut at = POINT::default();
        // SAFETY: the pixels read are `first..last` of the slice (looked at
        // above), and the box written is the part asked for, where the
        // system says it is. What is begun is ended.
        unsafe {
            let texture: ID3D11Texture2D = surface.BeginDraw(Some(&part), &mut at)?;
            self.context.UpdateSubresource(
                &texture,
                0,
                Some(&D3D11_BOX {
                    left: at.x as u32,
                    top: at.y as u32,
                    front: 0,
                    right: (at.x + width) as u32,
                    bottom: (at.y + height) as u32,
                    back: 1,
                }),
                pixels[first..last].as_ptr().cast(),
                stride as u32 * 4,
                0,
            );
            surface.EndDraw()
        }
    }

    fn canvas(&self, hwnd: HWND) -> Result<Canvas> {
        // SAFETY: a window of this thread's own (whoever shows a picture
        // names one of theirs); one that is gone is refused.
        unsafe {
            let target = self.composition.CreateTargetForHwnd(hwnd, true)?;
            let root = self.composition.CreateVisual()?;
            target.SetRoot(&root)?;
            Ok(Canvas {
                root,
                _target: target,
                shown: None,
            })
        }
    }
}

/// Where the parts of a picture go: each `(from, to)`, both `(x, y, width,
/// height)`. The middle is left out, where the program's window is.
type Part = ((i32, i32, i32, i32), (i32, i32, i32, i32));
fn parts(corner: i32, (width, height): (i32, i32)) -> Vec<Part> {
    // (from, how much of it, to, how large there), along one side.
    let along = |length: i32| {
        [
            (0, corner, 0, corner),
            (corner + BETWEEN / 2, 1, corner, length - corner * 2),
            (corner + BETWEEN, corner, length - corner, corner),
        ]
    };
    let mut parts = Vec::with_capacity(8);
    for (row, down) in along(height).into_iter().enumerate() {
        for (column, across) in along(width).into_iter().enumerate() {
            if (row, column) != (1, 1) {
                parts.push((
                    (across.0, down.0, across.1, down.1),
                    (across.2, down.2, across.3, down.3),
                ));
            }
        }
    }
    parts
}

/// Whether a picture with these corners can be laid around that size.
fn stretches(corner: i32, (width, height): (i32, i32)) -> bool {
    width > corner * 2 && height > corner * 2
}

impl Shown {
    /// Lay the picture out for a window of this size.
    fn lay(&mut self, size: (i32, i32)) -> Result<()> {
        if self.size == size {
            return Ok(());
        }
        if let Some(corner) = self.corner {
            for (visual, (from, to)) in self.parts.iter().zip(parts(corner, size)) {
                let scale = (to.2 as f32 / from.2 as f32, to.3 as f32 / from.3 as f32);
                // SAFETY: a visual of ours; the matrix is read in the call.
                unsafe {
                    visual.SetTransform2(&Matrix3x2 {
                        m11: scale.0,
                        m12: 0.0,
                        m21: 0.0,
                        m22: scale.1,
                        m31: to.0 as f32 - from.0 as f32 * scale.0,
                        m32: to.1 as f32 - from.1 as f32 * scale.1,
                    })?;
                }
            }
        }
        self.size = size;
        Ok(())
    }
}

impl State {
    fn ready(&mut self) -> bool {
        if self.device.is_some() {
            return true;
        }
        if !wanted() || self.failed.is_some_and(|at| at.elapsed() < TRY_AGAIN) {
            return false;
        }
        match Device::new() {
            Ok(device) => {
                self.device = Some(device);
                self.failed = None;
                self.generation += 1;
                true
            }
            Err(error) => {
                log::warn!("No device to compose borders with: {error}");
                self.failed = Some(Instant::now());
                false
            }
        }
    }

    fn show(
        &mut self,
        hwnd: HWND,
        look: Look,
        size: (i32, i32),
        corner: Option<i32>,
        picture: impl FnOnce() -> Picture,
    ) -> bool {
        if size.0 <= 0 || size.1 <= 0 || !self.ready() {
            return false;
        }
        let done = self.try_show(hwnd, look, size, corner, picture);
        self.after(done)
    }

    fn try_show(
        &mut self,
        hwnd: HWND,
        look: Look,
        size: (i32, i32),
        corner: Option<i32>,
        picture: impl FnOnce() -> Picture,
    ) -> Result<()> {
        let Some(device) = self.device.as_ref() else {
            return Ok(());
        };
        let canvas = match self.canvases.entry(hwnd.0 as isize) {
            std::collections::hash_map::Entry::Occupied(entry) => entry.into_mut(),
            std::collections::hash_map::Entry::Vacant(entry) => entry.insert(device.canvas(hwnd)?),
        };
        // (A given picture is another each time it is given.)
        if let Some(shown) = canvas.shown.as_mut() {
            if shown.look == look && !matches!(look, Look::Given { .. }) {
                if shown.size != size {
                    shown.lay(size)?;
                    self.dirty = true;
                }
                return Ok(());
            }
        }
        let picture = picture();
        if picture.width <= 0
            || picture.height <= 0
            || picture.pixels.len() != picture.width as usize * picture.height as usize
        {
            return Ok(());
        }
        let surface = device.surface(&picture)?;
        self.dirty = true;
        // Only its colours are others (the keyboard came or went): the
        // parts stay where they are, and show the new picture.
        if let Some(shown) = canvas.shown.as_mut() {
            if shown.corner == corner {
                for part in &shown.parts {
                    // SAFETY: a visual of ours, and a surface it holds.
                    unsafe { part.SetContent(&surface)? };
                }
                shown.surface = surface;
                shown.look = look;
                return shown.lay(size);
            }
        }
        let mut made = Vec::new();
        // SAFETY: visuals of this device's, held here and by the root.
        unsafe {
            canvas.shown = None;
            canvas.root.RemoveAllVisuals()?;
            let clips: Vec<Option<(i32, i32, i32, i32)>> = match corner {
                Some(corner) => parts(corner, size)
                    .iter()
                    .map(|(from, _)| Some(*from))
                    .collect(),
                None => vec![None],
            };
            for clip in clips {
                let visual = device.composition.CreateVisual()?;
                visual.SetContent(&surface)?;
                visual.SetBitmapInterpolationMode(
                    DCOMPOSITION_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR,
                )?;
                visual.SetBorderMode(DCOMPOSITION_BORDER_MODE_HARD)?;
                if let Some((x, y, width, height)) = clip {
                    visual.SetClip2(&D2D_RECT_F {
                        left: x as f32,
                        top: y as f32,
                        right: (x + width) as f32,
                        bottom: (y + height) as f32,
                    })?;
                }
                canvas
                    .root
                    .AddVisual(&visual, true, None::<&IDCompositionVisual>)?;
                made.push(visual);
            }
        }
        let mut shown = Shown {
            look,
            surface,
            corner,
            parts: made,
            size: (0, 0),
        };
        shown.lay(size)?;
        canvas.shown = Some(shown);
        Ok(())
    }

    /// What was done is shown (or will be, where more is to come).
    fn after(&mut self, done: Result<()>) -> bool {
        let done = done.and_then(|()| {
            if self.held > 0 || !self.dirty {
                return Ok(());
            }
            self.dirty = false;
            match &self.device {
                // SAFETY: a plain call to our own device.
                Some(device) => unsafe { device.composition.Commit() },
                None => Ok(()),
            }
        });
        if let Err(error) = &done {
            log::debug!("A border was not composed: {error}");
            self.look_after_device();
        }
        done.is_ok()
    }

    /// Let go of a device that was taken away (a new driver, a card that
    /// was reset), and of all it drew.
    fn look_after_device(&mut self) {
        self.looked = Some(Instant::now());
        let Some(device) = &self.device else {
            return;
        };
        // SAFETY: a plain question.
        if let Err(reason) = unsafe { device.d3d.GetDeviceRemovedReason() } {
            log::warn!("The device borders are composed with is gone ({reason}); another is made");
            self.canvases.clear();
            self.device = None;
            self.dirty = false;
            self.lost = true;
        }
    }
}

/// What a window that is to be drawn here is made with besides; nothing
/// where it is to be drawn the old way.
pub fn window_style() -> WINDOW_EX_STYLE {
    if with(State::ready).unwrap_or(false) {
        WS_EX_NOREDIRECTIONBITMAP
    } else {
        WINDOW_EX_STYLE(0)
    }
}

/// Whether a window of gevrek's is one that is drawn here.
pub fn draws(hwnd: HWND) -> bool {
    // SAFETY: a plain question about a window that may be gone.
    let style = unsafe { GetWindowLongW(hwnd, GWL_EXSTYLE) } as u32;
    style & WS_EX_NOREDIRECTIONBITMAP.0 != 0
}

/// Another number than before: what was shown is gone with its device.
pub fn generation() -> u64 {
    with(|state| state.generation).unwrap_or(0)
}

/// Whether everything is to be drawn again, on a device that is there.
pub fn to_be_drawn_again() -> bool {
    with(|state| {
        if state.device.is_some() && state.looked.is_none_or(|at| at.elapsed() >= LOOK_AFTER) {
            state.look_after_device();
        }
        if state.lost && state.ready() {
            state.lost = false;
            return true;
        }
        false
    })
    .unwrap_or(false)
}

/// While this is held, what is shown is seen when the last one is let go
/// of: all of it in one picture of the display.
pub struct Together(());

pub fn together() -> Together {
    with(|state| state.held += 1);
    Together(())
}

impl Drop for Together {
    fn drop(&mut self) {
        with(|state| {
            state.held = state.held.saturating_sub(1);
            state.after(Ok(()));
        });
    }
}

/// The window is gone, and what was drawn into it.
pub fn forget(hwnd: HWND) {
    with(|state| {
        state.canvases.remove(&(hwnd.0 as isize));
        state.tones.remove(&(hwnd.0 as isize));
    });
}

/// The colour and strength of a window's border from now on (seen when it
/// is next shown, `ring`).
pub fn tone(hwnd: HWND, color: (u8, u8, u8), alpha: u8) {
    with(|state| {
        state.tones.insert(hwnd.0 as isize, Tone { color, alpha });
    });
}

/// A border as large as its window.
pub fn ring(hwnd: HWND, size: (i32, i32), thickness: i32, style: BorderStyle) -> bool {
    with(|state| {
        let tone = state
            .tones
            .get(&(hwnd.0 as isize))
            .copied()
            .unwrap_or_default();
        let corner = ring_corner(thickness, style).filter(|corner| stretches(*corner, size));
        let look = Look::Ring {
            thickness,
            style,
            tone,
            whole: corner.is_none().then_some(size),
        };
        let drawn = corner.map_or(size, |corner| {
            let side = corner * 2 + BETWEEN;
            (side, side)
        });
        state.show(hwnd, look, size, corner, || {
            ring_picture(drawn, thickness, style, tone)
        })
    })
    .unwrap_or(false)
}

/// The same decoration around a frame that is as small as it can be drawn,
/// and how far its corners reach. `None` where it is not the same all along
/// its edges, or the frame is too small to be laid in parts.
fn small(spec: &DecorationSpec) -> Option<(DecorationSpec, i32)> {
    if spec.border_color_end.is_some() {
        return None;
    }
    let shifted = spec.shadow.map_or(0.0, |shadow| {
        shadow.offset_x.abs().max(shadow.offset_y.abs())
    });
    let reach = spec.corner_radius.max(0.0) + spec.border_inside.max(0.0) + shifted;
    let reach = reach.ceil() as i32 + 2;
    let corner = spec.margin + reach;
    if !stretches(corner, (spec.width(), spec.height())) {
        return None;
    }
    let mut small = spec.clone();
    small.frame_width = reach * 2 + BETWEEN;
    small.frame_height = small.frame_width;
    Some((small, corner))
}

/// Show a decoration in a window as large as it is, in parts. `false`
/// where it has to be one picture (`given`).
pub fn around(hwnd: HWND, spec: &DecorationSpec) -> bool {
    let Some((small, corner)) = small(spec) else {
        return false;
    };
    // (A direction nothing runs in tells no two apart.)
    let look = DecorationSpec {
        frame_width: 0,
        frame_height: 0,
        gradient_angle: 0.0,
        ..spec.clone()
    };
    with(|state| {
        state.show(
            hwnd,
            Look::Around(Box::new(look)),
            (spec.width(), spec.height()),
            Some(corner),
            || Picture {
                width: small.width(),
                height: small.height(),
                pixels: Prepared::new(&small).pixels().to_vec(),
            },
        )
    })
    .unwrap_or(false)
}

/// Show a whole picture in a window as large as it is. Where only its
/// border was `turned` since it was last shown, no more than that is drawn.
pub fn given(hwnd: HWND, picture: &Prepared, turned: bool) -> bool {
    let (width, height) = (picture.spec().width(), picture.spec().height());
    let look = Look::Given { width, height };
    with(|state| {
        if turned {
            let surface = state
                .canvases
                .get(&(hwnd.0 as isize))
                .and_then(|canvas| canvas.shown.as_ref())
                .filter(|shown| shown.look == look)
                .map(|shown| shown.surface.clone());
            if let (Some(surface), Some(device)) = (surface, &state.device) {
                let done = picture
                    .band_strips()
                    .into_iter()
                    .try_for_each(|strip| device.draw(&surface, picture.pixels(), width, strip));
                state.dirty = true;
                return state.after(done);
            }
        }
        state.show(hwnd, look, (width, height), None, || Picture {
            width,
            height,
            pixels: picture.pixels().to_vec(),
        })
    })
    .unwrap_or(false)
}

/// How far the corners of a border reach; none for one whose edges are not
/// the same all along.
fn ring_corner(thickness: i32, style: BorderStyle) -> Option<i32> {
    match style {
        BorderStyle::Dashed => None,
        BorderStyle::Rounded => Some(thickness + ROUND as i32 + 2),
        BorderStyle::Double => Some(thickness.max(3) + 2),
        _ => Some(thickness + 1),
    }
}

/// How much of a pixel lies in a rectangle with round corners, `inset`
/// pixels within a picture of this size.
fn covered(at: (i32, i32), size: (i32, i32), inset: i32, radius: f32) -> f32 {
    let half = |length: i32| length as f32 / 2.0 - inset as f32;
    let (half_w, half_h) = (half(size.0), half(size.1));
    if half_w <= 0.0 || half_h <= 0.0 {
        return 0.0;
    }
    let radius = radius.min(half_w).min(half_h).max(0.0);
    let from_middle = |at: i32, length: i32| (at as f32 + 0.5 - length as f32 / 2.0).abs();
    let x = from_middle(at.0, size.0) - (half_w - radius);
    let y = from_middle(at.1, size.1) - (half_h - radius);
    let distance = x.max(0.0).hypot(y.max(0.0)) + x.max(y).min(0.0) - radius;
    (0.5 - distance).clamp(0.0, 1.0)
}

/// A border, the shapes of `apply_border_window_region` with soft edges.
fn ring_picture(size: (i32, i32), thickness: i32, style: BorderStyle, tone: Tone) -> Picture {
    let (width, height) = size;
    let ring = |at, inset: i32, thick: i32, outer: f32, inner: f32| {
        covered(at, size, inset, outer) * (1.0 - covered(at, size, inset + thick, inner))
    };
    let strength = |at: (i32, i32)| -> f32 {
        match style {
            BorderStyle::Rounded => {
                // (As round inside as the old ring was: it fills the
                // corners Windows 11 leaves between the two.)
                let inner = ((ROUND * 2.0 - thickness as f32) / 2.0).max(0.0);
                ring(at, 0, thickness, ROUND, inner)
            }
            BorderStyle::Double => {
                let thick = (thickness / 3).max(1);
                let gap = (thickness - 2 * thick).max(1);
                ring(at, 0, thick, 0.0, 0.0).max(ring(at, thick + gap, thick, 0.0, 0.0))
            }
            BorderStyle::Dashed => {
                let dash = (thickness * 4).max(8);
                let every = dash + (thickness * 2).max(4);
                let level = at.1 < thickness || at.1 >= height - thickness;
                let upright = at.0 < thickness || at.0 >= width - thickness;
                let there = level && at.0 % every < dash || upright && at.1 % every < dash;
                f32::from(u8::from(there))
            }
            _ => ring(at, 0, thickness, 0.0, 0.0),
        }
    };
    let (r, g, b) = tone.color;
    let mut pixels = Vec::with_capacity(width.max(0) as usize * height.max(0) as usize);
    for y in 0..height {
        for x in 0..width {
            let alpha = strength((x, y)) * tone.alpha as f32 / 255.0;
            let part = |channel: u8| (channel as f32 * alpha).round() as u32;
            pixels.push(part(255) << 24 | part(r) << 16 | part(g) << 8 | part(b));
        }
    }
    Picture {
        width,
        height,
        pixels,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gevrek_engine::decoration_render::{Glow, Shadow};

    /// What the compositor makes of a picture that is laid in parts.
    fn laid(picture: &Picture, corner: i32, size: (i32, i32)) -> Vec<u32> {
        let mut seen = vec![0; (size.0 * size.1) as usize];
        for (from, to) in parts(corner, size) {
            for y in 0..to.3 {
                for x in 0..to.2 {
                    let source = (from.0 + x * from.2 / to.2, from.1 + y * from.3 / to.3);
                    seen[((to.1 + y) * size.0 + to.0 + x) as usize] =
                        picture.pixels[(source.1 * picture.width + source.0) as usize];
                }
            }
        }
        seen
    }

    fn assert_alike(parts: &[u32], whole: &[u32], what: &str) {
        assert_eq!(parts.len(), whole.len());
        for (index, (a, b)) in parts.iter().zip(whole).enumerate() {
            let near = a
                .to_le_bytes()
                .iter()
                .zip(b.to_le_bytes())
                .all(|(a, b)| a.abs_diff(b) <= 1);
            assert!(near, "{what}: pixel {index} is {a:08x}, not {b:08x}");
        }
    }

    #[test]
    fn a_border_in_parts_is_the_border() {
        let tone = Tone {
            color: (200, 100, 50),
            alpha: 180,
        };
        for style in [
            BorderStyle::Square,
            BorderStyle::Rounded,
            BorderStyle::Double,
        ] {
            for thickness in [1, 2, 3, 4, 9, 20] {
                let corner = ring_corner(thickness, style).unwrap();
                let side = corner * 2 + BETWEEN;
                let picture = ring_picture((side, side), thickness, style, tone);
                for size in [(120, 95), (corner * 2 + 1, 200)] {
                    assert!(stretches(corner, size));
                    assert_alike(
                        &laid(&picture, corner, size),
                        &ring_picture(size, thickness, style, tone).pixels,
                        &format!("{style:?} {thickness} {size:?}"),
                    );
                }
            }
        }
    }

    #[test]
    fn a_glow_in_parts_is_the_glow() {
        let spec = DecorationSpec {
            frame_width: 211,
            frame_height: 160,
            margin: 30,
            corner_radius: 9.0,
            border_outside: 2.0,
            border_inside: 1.0,
            border_color: [10, 200, 90],
            border_color_end: None,
            gradient_angle: 45.0,
            border_alpha: 230,
            glow: Some(Glow {
                radius: 18.0,
                color: [10, 200, 90],
                alpha: 120,
            }),
            shadow: Some(Shadow {
                radius: 20.0,
                offset_x: -3.0,
                offset_y: 7.0,
                color: [0, 0, 0],
                alpha: 140,
            }),
        };
        let (small, corner) = small(&spec).unwrap();
        let picture = Picture {
            width: small.width(),
            height: small.height(),
            pixels: Prepared::new(&small).pixels().to_vec(),
        };
        assert_alike(
            &laid(&picture, corner, (spec.width(), spec.height())),
            Prepared::new(&spec).pixels(),
            "glow",
        );
    }

    #[test]
    fn what_changes_along_an_edge_is_one_picture() {
        assert_eq!(ring_corner(3, BorderStyle::Dashed), None);
        let mut spec = DecorationSpec {
            frame_width: 400,
            frame_height: 300,
            margin: 4,
            corner_radius: 8.0,
            border_outside: 3.0,
            border_inside: 0.0,
            border_color: [255; 3],
            border_color_end: None,
            gradient_angle: 0.0,
            border_alpha: 255,
            glow: None,
            shadow: None,
        };
        assert!(small(&spec).is_some());
        spec.border_color_end = Some([0; 3]);
        assert!(small(&spec).is_none());
        spec.border_color_end = None;
        spec.frame_width = 12;
        assert!(small(&spec).is_none());
    }

    /// What the display shows of a border and of a glow, at two sizes, is
    /// what was drawn. (Needs a display somebody could look at: run it with
    /// `--ignored`.)
    #[test]
    #[ignore = "looks at the display"]
    fn the_display_shows_what_was_drawn() {
        use windows::Win32::Foundation::{COLORREF, LPARAM, LRESULT, WPARAM};
        use windows::Win32::Graphics::Dwm::DwmFlush;
        use windows::Win32::Graphics::Gdi::*;
        use windows::Win32::UI::WindowsAndMessaging::*;

        unsafe extern "system" fn black(
            hwnd: HWND,
            msg: u32,
            wparam: WPARAM,
            lparam: LPARAM,
        ) -> LRESULT {
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        const AT: (i32, i32) = (60, 60);
        /// The display's pixels where the window is, without their alpha.
        fn seen(size: (i32, i32)) -> Vec<u32> {
            // SAFETY: what is made here is let go of here; the bits are
            // copied while the bitmap lives.
            unsafe {
                for _ in 0..6 {
                    let _ = DwmFlush();
                }
                let screen = GetDC(None);
                let memory = CreateCompatibleDC(Some(screen));
                let info = BITMAPINFO {
                    bmiHeader: BITMAPINFOHEADER {
                        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                        biWidth: size.0,
                        biHeight: -size.1,
                        biPlanes: 1,
                        biBitCount: 32,
                        ..Default::default()
                    },
                    ..Default::default()
                };
                let mut bits = std::ptr::null_mut();
                let bitmap =
                    CreateDIBSection(Some(memory), &info, DIB_RGB_COLORS, &mut bits, None, 0)
                        .unwrap();
                let before = SelectObject(memory, bitmap.into());
                BitBlt(
                    memory,
                    0,
                    0,
                    size.0,
                    size.1,
                    Some(screen),
                    AT.0,
                    AT.1,
                    SRCCOPY,
                )
                .unwrap();
                let _ = GdiFlush();
                let pixels =
                    std::slice::from_raw_parts(bits as *const u32, (size.0 * size.1) as usize)
                        .iter()
                        .map(|pixel| pixel & 0xff_ffff)
                        .collect();
                SelectObject(memory, before);
                let _ = DeleteObject(bitmap.into());
                let _ = DeleteDC(memory);
                ReleaseDC(None, screen);
                pixels
            }
        }
        /// How many pixels are others than what was drawn, over black.
        fn others(seen: &[u32], drawn: &[u32]) -> usize {
            seen.iter()
                .zip(drawn)
                .filter(|(seen, drawn)| {
                    seen.to_le_bytes()[..3]
                        .iter()
                        .zip(&drawn.to_le_bytes()[..3])
                        .any(|(a, b)| a.abs_diff(*b) > 6)
                })
                .count()
        }

        // SAFETY: windows of this test's own, destroyed at its end.
        unsafe {
            let class = windows::core::w!("Gevrek_BorderComposedTest");
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(black),
                lpszClassName: class,
                hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0),
                ..Default::default()
            });
            let make = |style, inset: i32| {
                CreateWindowExW(
                    WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | style,
                    class,
                    windows::core::w!(""),
                    WS_POPUP | WS_VISIBLE,
                    AT.0 - inset,
                    AT.1 - inset,
                    500 + inset * 2,
                    400 + inset * 2,
                    None,
                    None,
                    None,
                    None,
                )
                .unwrap()
            };
            let behind = make(WINDOW_EX_STYLE(0), 20);
            let _ = UpdateWindow(behind);
            let style = window_style();
            assert_ne!(style.0, 0, "there is no device");
            let hwnd = make(WS_EX_LAYERED | WS_EX_TRANSPARENT | style, 0);
            SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA).unwrap();
            assert!(draws(hwnd));
            let color = Tone {
                color: (240, 120, 30),
                alpha: 200,
            };
            let mut wrong = Vec::new();
            let mut check = |what: &str, size: (i32, i32), drawn: &[u32]| {
                let count = others(&seen(size), drawn);
                println!(
                    "{what} {size:?}: {count} pixels of {} are others",
                    drawn.len()
                );
                if count > 0 {
                    wrong.push(format!("{what} {size:?}: {count}"));
                }
            };
            let sized = |size: (i32, i32)| {
                SetWindowPos(
                    hwnd,
                    None,
                    AT.0,
                    AT.1,
                    size.0,
                    size.1,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                )
                .unwrap();
            };
            for style in [
                BorderStyle::Square,
                BorderStyle::Rounded,
                BorderStyle::Double,
                BorderStyle::Dashed,
            ] {
                for size in [(500, 400), (333, 251)] {
                    sized(size);
                    tone(hwnd, color.color, color.alpha);
                    assert!(ring(hwnd, size, 6, style));
                    let drawn = ring_picture(size, 6, style, color).pixels;
                    check(&format!("{style:?}"), size, &drawn);
                }
            }
            // Cut, as at the edge of a display.
            let size = (333, 251);
            tone(hwnd, color.color, color.alpha);
            assert!(ring(hwnd, size, 6, BorderStyle::Square));
            assert!(SetWindowRgn(hwnd, Some(CreateRectRgn(0, 0, 200, 251)), true) != 0);
            let mut drawn = ring_picture(size, 6, BorderStyle::Square, color).pixels;
            for (index, pixel) in drawn.iter_mut().enumerate() {
                if index as i32 % size.0 >= 200 {
                    *pixel = 0;
                }
            }
            check("cut", size, &drawn);
            SetWindowRgn(hwnd, Some(HRGN::default()), true);

            let spec = |end, angle, frame: (i32, i32)| DecorationSpec {
                frame_width: frame.0,
                frame_height: frame.1,
                margin: 24,
                corner_radius: 8.0,
                border_outside: 3.0,
                border_inside: 0.0,
                border_color: [240, 120, 30],
                border_color_end: end,
                gradient_angle: angle,
                border_alpha: 255,
                glow: Some(Glow {
                    radius: 20.0,
                    color: [240, 120, 30],
                    alpha: 160,
                }),
                shadow: None,
            };
            for frame in [(440, 340), (300, 200)] {
                let glow = spec(None, 0.0, frame);
                let size = (glow.width(), glow.height());
                sized(size);
                assert!(around(hwnd, &glow));
                check("glow", size, Prepared::new(&glow).pixels());
            }
            let mut turning = Prepared::new(&spec(Some([30, 60, 250]), 0.0, (300, 200)));
            let size = (turning.spec().width(), turning.spec().height());
            assert!(given(hwnd, &turning, false));
            check("gradient", size, turning.pixels());
            turning.turn(130.0);
            assert!(given(hwnd, &turning, true));
            check("turned", size, turning.pixels());

            // What a change of size costs, the window's own aside.
            tone(hwnd, color.color, color.alpha);
            let since = Instant::now();
            for step in 0..500 {
                ring(hwnd, (300 + step % 200, 300), 6, BorderStyle::Rounded);
            }
            println!("a change of size: {:?}", since.elapsed() / 500);
            let since = Instant::now();
            for step in 0..200 {
                tone(hwnd, color.color, step as u8);
                ring(hwnd, (300, 300), 6, BorderStyle::Rounded);
            }
            println!("a change of colour: {:?}", since.elapsed() / 200);

            let _ = DestroyWindow(hwnd);
            let _ = DestroyWindow(behind);
            forget(hwnd);
            assert!(wrong.is_empty(), "{wrong:#?}");
        }
    }
}
