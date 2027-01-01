//! One display, by desktop duplication: Windows hands over the picture its
//! compositor made, with what moved in it and what changed. Only that is
//! copied from the graphics card.

use super::{out_of_reach, pointer};
use crate::screen::{locked, Move, Placed, Rect, Screen};
use crate::session::Manners;
use anyhow::{anyhow, Result};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::Interface;
use windows::Win32::Foundation::{HMODULE, RECT};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_UNKNOWN;
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D, D3D11_BOX,
    D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAP_READ, D3D11_SDK_VERSION,
    D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_MODE_ROTATION, DXGI_MODE_ROTATION_ROTATE180,
    DXGI_MODE_ROTATION_ROTATE270, DXGI_MODE_ROTATION_ROTATE90, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, IDXGIAdapter1, IDXGIFactory1, IDXGIOutput, IDXGIOutput1, IDXGIOutput5,
    IDXGIOutputDuplication, IDXGIResource, DXGI_ERROR_WAIT_TIMEOUT, DXGI_OUTDUPL_FRAME_INFO,
    DXGI_OUTDUPL_MOVE_RECT, DXGI_OUTDUPL_POINTER_SHAPE_INFO,
};

pub struct Of {
    pub screen: Arc<Screen>,
    pub manners: Arc<Mutex<Manners>>,
    pub device: String,
    pub placed: Placed,
    pub stop: Arc<AtomicBool>,
}

impl Of {
    fn stopped(&self) -> bool {
        self.stop.load(Ordering::SeqCst)
    }
}

/// Capture until it is told to stop. Windows takes the picture away for
/// many reasons (another mode, a game, the lock screen): it is asked for
/// again.
pub fn run(of: &Of) {
    let mut said = false;
    while !of.stopped() {
        let error = match Duplicate::new(of) {
            Ok(mut duplicate) => {
                of.screen.set_unseen(false);
                said = false;
                match duplicate.run(of) {
                    Ok(()) => return,
                    Err(error) => {
                        log::debug!("{} is no longer duplicated: {error:#}", of.device);
                        continue;
                    }
                }
            }
            Err(error) => error,
        };
        if out_of_reach() {
            of.screen.set_unseen(true);
            of.placed.surface.blank();
            of.screen.ring();
        } else if !said {
            log::warn!("{} cannot be captured now: {error:#}", of.device);
            said = true;
        }
        // (Not again and again at once.)
        std::thread::sleep(Duration::from_millis(250));
    }
}

struct Duplicate {
    context: ID3D11DeviceContext,
    duplication: IDXGIOutputDuplication,
    /// Where the processor can read the picture.
    readable: ID3D11Texture2D,
    width: i32,
    height: i32,
    rotation: DXGI_MODE_ROTATION,
    /// The picture as it stands on a display that is turned.
    turned: Vec<u8>,
    first: bool,
    pointer_here: bool,
    hot: (i32, i32),
}

fn find(device: &str) -> Result<(IDXGIAdapter1, IDXGIOutput)> {
    // SAFETY: calls of COM objects that are held; each description is
    // copied out.
    unsafe {
        let factory: IDXGIFactory1 = CreateDXGIFactory1()?;
        for number in 0.. {
            let Ok(adapter) = factory.EnumAdapters1(number) else {
                break;
            };
            for number in 0.. {
                let Ok(output) = adapter.EnumOutputs(number) else {
                    break;
                };
                let name = output.GetDesc()?.DeviceName;
                let end = name.iter().position(|letter| *letter == 0);
                if String::from_utf16_lossy(&name[..end.unwrap_or(name.len())]) == device {
                    return Ok((adapter, output));
                }
            }
        }
    }
    Err(anyhow!("no graphics card has it"))
}

impl Duplicate {
    fn new(of: &Of) -> Result<Self> {
        let (adapter, output) = find(&of.device)?;
        // SAFETY: calls of COM objects that are held, with structures that
        // live through them.
        unsafe {
            let (mut device, mut context) = (None, None);
            D3D11CreateDevice(
                &adapter,
                D3D_DRIVER_TYPE_UNKNOWN,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )?;
            let device: ID3D11Device = device.ok_or_else(|| anyhow!("no device"))?;
            let context = context.ok_or_else(|| anyhow!("no device context"))?;
            // (The newer way turns the colours of an HDR display into
            // plain ones by itself.)
            let duplication = match output.cast::<IDXGIOutput5>() {
                Ok(output) => output.DuplicateOutput1(&device, 0, &[DXGI_FORMAT_B8G8R8A8_UNORM]),
                Err(error) => Err(error),
            }
            .or_else(|_| output.cast::<IDXGIOutput1>()?.DuplicateOutput(&device))?;
            let desc = duplication.GetDesc();
            let rotation = desc.Rotation;
            let sideways =
                rotation == DXGI_MODE_ROTATION_ROTATE90 || rotation == DXGI_MODE_ROTATION_ROTATE270;
            let surface = &of.placed.surface;
            let (width, height) = if sideways {
                (surface.height, surface.width)
            } else {
                (surface.width, surface.height)
            };
            let mut readable = None;
            device.CreateTexture2D(
                &D3D11_TEXTURE2D_DESC {
                    Width: width as u32,
                    Height: height as u32,
                    MipLevels: 1,
                    ArraySize: 1,
                    Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    SampleDesc: DXGI_SAMPLE_DESC {
                        Count: 1,
                        Quality: 0,
                    },
                    Usage: D3D11_USAGE_STAGING,
                    BindFlags: 0,
                    CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                    MiscFlags: 0,
                },
                None,
                Some(&mut readable),
            )?;
            Ok(Self {
                context,
                duplication,
                readable: readable.ok_or_else(|| anyhow!("no texture"))?,
                width,
                height,
                rotation,
                turned: Vec::new(),
                first: true,
                pointer_here: false,
                hot: (0, 0),
            })
        }
    }

    /// `Ok` when it was told to stop.
    fn run(&mut self, of: &Of) -> Result<()> {
        while !of.stopped() {
            let began = Instant::now();
            if self.frame(of)? {
                // What changes in between comes with the next one.
                let frame = Duration::from_secs(1) / locked(&of.manners).max_fps.max(1);
                if let Some(rest) = frame.checked_sub(began.elapsed()) {
                    std::thread::sleep(rest.min(Duration::from_millis(100)));
                }
            }
        }
        Ok(())
    }

    /// Wait for the next picture and take it over. Whether one came.
    fn frame(&mut self, of: &Of) -> Result<bool> {
        let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
        let mut resource: Option<IDXGIResource> = None;
        // SAFETY: both are filled by the call and live through it.
        let came = unsafe {
            self.duplication
                .AcquireNextFrame(100, &mut info, &mut resource)
        };
        match came {
            Err(error) if error.code() == DXGI_ERROR_WAIT_TIMEOUT => return Ok(false),
            came => came?,
        }
        let looked = self.look(of, &info, resource);
        // SAFETY: the frame that was got above is given back, once.
        let released = unsafe { self.duplication.ReleaseFrame() };
        let copied = looked?;
        released?;
        if let Some((moves, changed)) = copied {
            if self.read(of, &moves, &changed)? {
                of.screen.ring();
            }
        }
        Ok(true)
    }

    /// The pointer, and what of the picture is to be read (copied to where
    /// it can be).
    fn look(
        &mut self,
        of: &Of,
        info: &DXGI_OUTDUPL_FRAME_INFO,
        resource: Option<IDXGIResource>,
    ) -> Result<Option<(Vec<Move>, Vec<Rect>)>> {
        if info.PointerShapeBufferSize > 0 {
            let mut bytes = vec![0u8; info.PointerShapeBufferSize as usize];
            let mut needed = 0;
            let mut shape = DXGI_OUTDUPL_POINTER_SHAPE_INFO::default();
            // SAFETY: the buffer is as long as is said, and lives through
            // the call as the others do.
            unsafe {
                self.duplication.GetFramePointerShape(
                    bytes.len() as u32,
                    bytes.as_mut_ptr().cast(),
                    &mut needed,
                    &mut shape,
                )?;
            }
            self.hot = (shape.HotSpot.x, shape.HotSpot.y);
            if let Some(shape) = pointer::shape(
                shape.Type,
                shape.Width as usize,
                shape.Height as usize,
                shape.Pitch as usize,
                self.hot,
                &bytes,
            ) {
                of.screen.pointer_looks(shape);
            }
        }
        if info.LastMouseUpdateTime != 0 {
            let at = info.PointerPosition;
            if at.Visible.as_bool() {
                self.pointer_here = true;
                of.screen.pointer_at(
                    of.placed.x + at.Position.x + self.hot.0,
                    of.placed.y + at.Position.y + self.hot.1,
                    true,
                );
            } else if std::mem::take(&mut self.pointer_here) {
                // Gone from this display: to another, which says so itself,
                // or hidden by a program.
                let pointer = of.screen.pointer();
                if of.placed.rect().contains(pointer.x, pointer.y) {
                    of.screen.pointer_at(pointer.x, pointer.y, false);
                }
            }
        }
        if info.LastPresentTime == 0 && !self.first {
            return Ok(None);
        }
        let Some(resource) = resource else {
            return Ok(None);
        };
        let texture: ID3D11Texture2D = resource.cast()?;
        let whole = Rect::new(0, 0, self.width, self.height);
        let (moves, changed) = if std::mem::take(&mut self.first) {
            (Vec::new(), vec![whole])
        } else {
            self.said(info)?
        };
        for rect in changed.iter().copied().chain(moves.iter().map(|m| m.to)) {
            let rect = rect.and(&whole);
            if rect.is_empty() {
                continue;
            }
            // SAFETY: both textures are held; the box is within them.
            unsafe {
                self.context.CopySubresourceRegion(
                    &self.readable,
                    0,
                    rect.x as u32,
                    rect.y as u32,
                    0,
                    &texture,
                    0,
                    Some(&D3D11_BOX {
                        left: rect.x as u32,
                        top: rect.y as u32,
                        front: 0,
                        right: rect.right() as u32,
                        bottom: rect.bottom() as u32,
                        back: 1,
                    }),
                );
            }
        }
        Ok(Some((moves, changed)))
    }

    /// What Windows says moved and changed.
    fn said(&self, info: &DXGI_OUTDUPL_FRAME_INFO) -> Result<(Vec<Move>, Vec<Rect>)> {
        let room = info.TotalMetadataBufferSize as usize;
        if room == 0 {
            return Ok((Vec::new(), Vec::new()));
        }
        let mut moves =
            vec![DXGI_OUTDUPL_MOVE_RECT::default(); room / size_of::<DXGI_OUTDUPL_MOVE_RECT>() + 1];
        let mut dirty = vec![RECT::default(); room / size_of::<RECT>() + 1];
        let mut used = 0u32;
        // SAFETY: each list is as long as is said (in bytes), lives through
        // its call, and is cut to what was written.
        unsafe {
            self.duplication.GetFrameMoveRects(
                size_of_val(&moves[..]) as u32,
                moves.as_mut_ptr(),
                &mut used,
            )?;
            moves.truncate(used as usize / size_of::<DXGI_OUTDUPL_MOVE_RECT>());
            self.duplication.GetFrameDirtyRects(
                size_of_val(&dirty[..]) as u32,
                dirty.as_mut_ptr(),
                &mut used,
            )?;
            dirty.truncate(used as usize / size_of::<RECT>());
        }
        let rect = |r: &RECT| Rect::new(r.left, r.top, r.right - r.left, r.bottom - r.top);
        Ok((
            moves
                .iter()
                .map(|step| Move {
                    from_x: step.SourcePoint.x,
                    from_y: step.SourcePoint.y,
                    to: rect(&step.DestinationRect),
                })
                .collect(),
            dirty.iter().map(rect).collect(),
        ))
    }

    /// Take over what was copied. Whether anything differs.
    fn read(&mut self, of: &Of, moves: &[Move], changed: &[Rect]) -> Result<bool> {
        let surface = &of.placed.surface;
        // SAFETY: the texture is one the processor may read; it stays
        // mapped until the bytes were used, and they reach as far as the
        // system says a row and the texture's height do.
        unsafe {
            let mut mapped = Default::default();
            self.context
                .Map(&self.readable, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
            let stride = mapped.RowPitch as usize;
            let bytes = std::slice::from_raw_parts(
                mapped.pData.cast::<u8>(),
                stride * (self.height as usize - 1) + self.width as usize * 4,
            );
            let turn = Turn {
                rotation: self.rotation,
                width: self.width,
                height: self.height,
            };
            let differs = if turn.is_none() {
                surface.show(bytes, stride, moves, changed)
            } else {
                // (A turned display is rare: what moved is what changed.)
                self.turned
                    .resize((surface.width * surface.height) as usize * 4, 0);
                let whole = Rect::new(0, 0, self.width, self.height);
                let changed: Vec<Rect> = changed
                    .iter()
                    .copied()
                    .chain(moves.iter().map(|step| step.to))
                    .map(|rect| rect.and(&whole))
                    .filter(|rect| !rect.is_empty())
                    .collect();
                for rect in &changed {
                    turn.pixels(
                        bytes,
                        stride,
                        rect,
                        &mut self.turned,
                        surface.width as usize,
                    );
                }
                let changed: Vec<Rect> = changed.iter().map(|rect| turn.rect(rect)).collect();
                surface.show(&self.turned, surface.width as usize * 4, &[], &changed)
            };
            self.context.Unmap(&self.readable, 0);
            Ok(differs)
        }
    }
}

/// How the picture lies on the card, and how it stands on the display.
struct Turn {
    rotation: DXGI_MODE_ROTATION,
    width: i32,
    height: i32,
}

impl Turn {
    fn is_none(&self) -> bool {
        ![
            DXGI_MODE_ROTATION_ROTATE90,
            DXGI_MODE_ROTATION_ROTATE180,
            DXGI_MODE_ROTATION_ROTATE270,
        ]
        .contains(&self.rotation)
    }

    fn point(&self, x: i32, y: i32) -> (i32, i32) {
        match self.rotation {
            DXGI_MODE_ROTATION_ROTATE90 => (self.height - 1 - y, x),
            DXGI_MODE_ROTATION_ROTATE180 => (self.width - 1 - x, self.height - 1 - y),
            DXGI_MODE_ROTATION_ROTATE270 => (y, self.width - 1 - x),
            _ => (x, y),
        }
    }

    fn rect(&self, rect: &Rect) -> Rect {
        let (ax, ay) = self.point(rect.x, rect.y);
        let (bx, by) = self.point(rect.right() - 1, rect.bottom() - 1);
        Rect::new(
            ax.min(bx),
            ay.min(by),
            (ax - bx).abs() + 1,
            (ay - by).abs() + 1,
        )
    }

    fn pixels(&self, from: &[u8], stride: usize, rect: &Rect, to: &mut [u8], width: usize) {
        for y in rect.y..rect.bottom() {
            for x in rect.x..rect.right() {
                let source = y as usize * stride + x as usize * 4;
                let (x, y) = self.point(x, y);
                let target = (y as usize * width + x as usize) * 4;
                to[target..target + 4].copy_from_slice(&from[source..source + 4]);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_turned_display_stands_upright() {
        // Three wide, two high on the card:  0 1 2
        //                                    3 4 5
        let card: Vec<u8> = (0..6u32).flat_map(u32::to_le_bytes).collect();
        let whole = Rect::new(0, 0, 3, 2);
        let turned = |rotation, width: usize| {
            let turn = Turn {
                rotation,
                width: 3,
                height: 2,
            };
            let mut out = vec![0; 24];
            turn.pixels(&card, 12, &whole, &mut out, width);
            let numbers: Vec<u8> = out.chunks(4).map(|pixel| pixel[0]).collect();
            (numbers, turn.rect(&Rect::new(0, 0, 1, 1)))
        };
        assert_eq!(
            turned(DXGI_MODE_ROTATION_ROTATE90, 2),
            (vec![3, 0, 4, 1, 5, 2], Rect::new(1, 0, 1, 1))
        );
        assert_eq!(
            turned(DXGI_MODE_ROTATION_ROTATE180, 3),
            (vec![5, 4, 3, 2, 1, 0], Rect::new(2, 1, 1, 1))
        );
        assert_eq!(
            turned(DXGI_MODE_ROTATION_ROTATE270, 2),
            (vec![2, 5, 1, 4, 0, 3], Rect::new(0, 2, 1, 1))
        );
    }
}
