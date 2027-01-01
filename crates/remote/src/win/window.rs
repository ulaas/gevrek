//! One window, through Windows.Graphics.Capture: the picture the compositor
//! has of it, whether it is covered by others or out of sight on a workspace
//! that is not shown (gevrek cloaks those; the compositor goes on with them).
//! A window that is minimised has no picture, and is brought back without
//! being given the keyboard.
//!
//! Windows has one keyboard focus and one pointer. A window that is typed
//! into or pressed from afar is brought to the front here first, as a press
//! at this machine would.

use super::input::Sent;
use crate::screen::{locked, Layout, Placed, Screen, Surface};
use crate::session::Manners;
use crate::windows::Shown;
use crate::wm::Floats;
use crate::{Input, Key};
use anyhow::{anyhow, bail, Context, Result};
use gevrek_model::remote::RemoteWindow;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::{factory, Interface, BOOL, PWSTR};
use windows::Foundation::TypedEventHandler;
use windows::Graphics::Capture::{
    Direct3D11CaptureFrame, Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession,
};
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Graphics::SizeInt32;
use windows::Win32::Foundation::{CloseHandle, HMODULE, HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D, D3D11_CPU_ACCESS_READ,
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAPPED_SUBRESOURCE, D3D11_MAP_READ, D3D11_SDK_VERSION,
    D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING,
};
use windows::Win32::Graphics::Dwm::{
    DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DWM_CLOAKED_SHELL,
};
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::System::WinRT::Direct3D11::{
    CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess,
};
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetAncestor, GetForegroundWindow, GetSystemMetrics, GetWindow, GetWindowLongPtrW,
    GetWindowRect, GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId, IsIconic,
    IsWindow, IsWindowVisible, PostMessageW, SetForegroundWindow, SetWindowPos, ShowWindow,
    WindowFromPoint, GA_ROOTOWNER, GWL_EXSTYLE, GW_OWNER, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
    SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOZORDER, SW_SHOWNOACTIVATE, WM_CLOSE,
    WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
};

fn handle(window: u64) -> HWND {
    HWND(window as usize as *mut _)
}

fn title(hwnd: HWND) -> String {
    // SAFETY: the text goes into a buffer of the length that is said.
    unsafe {
        let mut text = vec![0u16; GetWindowTextLengthW(hwnd).max(0) as usize + 1];
        let length = GetWindowTextW(hwnd, &mut text).max(0) as usize;
        String::from_utf16_lossy(&text[..length])
    }
}

/// The program's name without its folder and extension.
fn app(hwnd: HWND) -> String {
    let mut path = [0u16; 1024];
    let mut length = path.len() as u32;
    // SAFETY: the process is closed again; the buffer is as long as is said.
    let known = unsafe {
        let mut process = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut process));
        OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process).and_then(|process| {
            let known = QueryFullProcessImageNameW(
                process,
                PROCESS_NAME_WIN32,
                PWSTR(path.as_mut_ptr()),
                &mut length,
            );
            let _ = CloseHandle(process);
            known
        })
    };
    if known.is_err() {
        return String::new();
    }
    let path = String::from_utf16_lossy(&path[..length as usize]);
    std::path::Path::new(&path)
        .file_stem()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// What is seen of a window: without the invisible border it is resized by.
fn seen(hwnd: HWND) -> Option<RECT> {
    let mut rect = RECT::default();
    // SAFETY: a rectangle is filled, whose size is said.
    unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            (&raw mut rect).cast(),
            size_of::<RECT>() as u32,
        )
    }
    .ok()?;
    Some(rect)
}

/// Whether a person would call it a window of a program.
fn is_one(hwnd: HWND) -> bool {
    // SAFETY: plain questions about a window that may be gone; the
    // attribute is a number whose size is said.
    unsafe {
        let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        let own = style & WS_EX_APPWINDOW.0 != 0;
        let side = style & (WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0) != 0;
        let owned = GetWindow(hwnd, GW_OWNER).is_ok_and(|owner| !owner.is_invalid());
        if !IsWindowVisible(hwnd).as_bool() || !own && (side || owned) {
            return false;
        }
        // (Cloaked by the system's shell: a program of the Store that
        // sleeps, not a window on a workspace out of sight.)
        let mut cloaked = 0u32;
        let _ = DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            (&raw mut cloaked).cast(),
            size_of::<u32>() as u32,
        );
        cloaked & DWM_CLOAKED_SHELL == 0 && GetWindowTextLengthW(hwnd) > 0
    }
}

/// The windows there are, in an order that stays.
pub fn open_windows() -> Vec<RemoteWindow> {
    unsafe extern "system" fn one(hwnd: HWND, found: LPARAM) -> BOOL {
        // SAFETY: `found` is the list below, which outlives the call.
        unsafe { (*(found.0 as *mut Vec<HWND>)).push(hwnd) };
        BOOL(1)
    }
    let mut found: Vec<HWND> = Vec::new();
    // SAFETY: the list lives through the call, and only the callback above
    // writes to it, on this thread.
    let _ = unsafe { EnumWindows(Some(one), LPARAM(&raw mut found as isize)) };
    let mut windows: Vec<RemoteWindow> = found
        .into_iter()
        .filter(|hwnd| is_one(*hwnd))
        .map(|hwnd| {
            let rect = seen(hwnd).unwrap_or_default();
            RemoteWindow {
                window: hwnd.0 as usize as u64,
                title: title(hwnd),
                app: app(hwnd),
                width: rect.right - rect.left,
                height: rect.bottom - rect.top,
            }
        })
        .collect();
    windows.sort_by_key(|window| window.window);
    windows
}

pub fn ask_to_close(window: u64) -> Result<()> {
    let hwnd = handle(window);
    if !is_one(hwnd) {
        bail!("That window is gone");
    }
    // SAFETY: a message without pointers.
    unsafe { PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0)) }
        .context("Windows did not pass that on (its program may run as an administrator)")
}

/// The thread that captures, until this goes.
struct Capture {
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Drop for Capture {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Show a window on a screen of its own. `gone` is called when the window
/// is, or its pictures end.
pub fn show_window(
    window: u64,
    manners: Arc<Mutex<Manners>>,
    gone: impl Fn() + Send + 'static,
) -> Result<Shown> {
    if !is_one(handle(window)) {
        bail!("that window is gone");
    }
    let screen = Arc::new(Screen::default());
    let stop = Arc::new(AtomicBool::new(false));
    let thread = {
        let (screen, stop) = (Arc::clone(&screen), Arc::clone(&stop));
        std::thread::Builder::new()
            .name("gevrek-remote-window".to_string())
            .spawn(move || {
                if let Err(error) = capture(handle(window), &screen, &manners, &stop) {
                    log::warn!("a window is no longer shown: {error:#}");
                }
                gone();
            })?
    };
    Ok(Shown {
        screen,
        input: Box::new(Hands {
            window,
            sent: Sent::default(),
            pointed: (0, 0),
            floats: None,
        }),
        capture: Box::new(Capture {
            stop,
            thread: Some(thread),
        }),
    })
}

/// A capture that is under way, ended in the order Windows wants.
struct Running {
    session: GraphicsCaptureSession,
    pool: Direct3D11CaptureFramePool,
}

impl Running {
    fn new(
        shared: &IDirect3DDevice,
        item: &GraphicsCaptureItem,
        size: SizeInt32,
        came: mpsc::SyncSender<()>,
    ) -> Result<Self> {
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(shared, PIXELS, 2, size)?;
        let running = Self {
            session: pool.CreateCaptureSession(item)?,
            pool,
        };
        running
            .pool
            .FrameArrived(&TypedEventHandler::new(move |_, _| {
                let _ = came.try_send(());
                Ok(())
            }))?;
        // (The pointer is drawn by who looks; the yellow border tells the
        // person at the machine nothing a notice has not. Older Windows has
        // neither switch.)
        let _ = running.session.SetIsCursorCaptureEnabled(false);
        let _ = running.session.SetIsBorderRequired(false);
        running.session.StartCapture()?;
        Ok(running)
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.session.Close();
        let _ = self.pool.Close();
    }
}

const PIXELS: DirectXPixelFormat = DirectXPixelFormat::B8G8R8A8UIntNormalized;

/// `Ok` when it was told to stop, or the window is gone.
fn capture(
    hwnd: HWND,
    screen: &Arc<Screen>,
    manners: &Mutex<Manners>,
    stop: &AtomicBool,
) -> Result<()> {
    // SAFETY: calls of COM objects that are held, with structures that live
    // through them. (The first fails where this thread is one already.)
    let (device, context, shared, item) = unsafe {
        let _ = RoInitialize(RO_INIT_MULTITHREADED);
        let (mut device, mut context) = (None, None);
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            Some(&mut context),
        )?;
        let device: ID3D11Device = device.ok_or_else(|| anyhow!("no device"))?;
        let context: ID3D11DeviceContext = context.ok_or_else(|| anyhow!("no device context"))?;
        let shared: IDirect3DDevice =
            CreateDirect3D11DeviceFromDXGIDevice(&device.cast::<IDXGIDevice>()?)?.cast()?;
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }
        let item: GraphicsCaptureItem =
            factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?.CreateForWindow(hwnd)?;
        (device, context, shared, item)
    };
    let (came, comes) = mpsc::sync_channel(1);
    // (One that was minimised may have no size yet.)
    let mut size = item.Size()?;
    (size.Width, size.Height) = (size.Width.max(1), size.Height.max(1));
    let mut running = Running::new(&shared, &item, size, came.clone())?;

    let mut readable: Option<ID3D11Texture2D> = None;
    let mut surface: Option<Arc<Surface>> = None;
    while !stop.load(Ordering::SeqCst) {
        let waited = comes.recv_timeout(Duration::from_millis(250));
        // SAFETY: plain questions about a window that may be gone.
        unsafe {
            if !IsWindow(Some(hwnd)).as_bool() {
                return Ok(());
            }
            // (It changes as it goes on: a browser's with each page.)
            screen.set_title(&title(hwnd));
            if waited.is_err() {
                if IsIconic(hwnd).as_bool() {
                    let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                }
                continue;
            }
        }
        let began = Instant::now();
        // (The newest of those that wait.)
        let mut frame: Option<Direct3D11CaptureFrame> = None;
        while let Ok(next) = running.pool.TryGetNextFrame() {
            if let Some(old) = frame.replace(next) {
                let _ = old.Close();
            }
        }
        let Some(frame) = frame else {
            continue;
        };
        let now = frame.ContentSize()?;
        if (now.Width, now.Height) != (size.Width, size.Height) {
            // Begun again: a new capture gives a picture at once, where the
            // old one with more room would wait until something is drawn.
            size = SizeInt32 {
                Width: now.Width.max(1),
                Height: now.Height.max(1),
            };
            let _ = frame.Close();
            running = Running::new(&shared, &item, size, came.clone())?;
            readable = None;
            continue;
        }
        let shown = match &surface {
            Some(known) if (known.width, known.height) == (size.Width, size.Height) => {
                Arc::clone(known)
            }
            _ => {
                let new = Arc::new(Surface::new(&title(hwnd), size.Width, size.Height));
                surface = Some(Arc::clone(&new));
                screen.set_displays(vec![Placed {
                    x: 0,
                    y: 0,
                    surface: Arc::clone(&new),
                }]);
                new
            }
        };
        let texture: ID3D11Texture2D = {
            let access: IDirect3DDxgiInterfaceAccess = frame.Surface()?.cast()?;
            // SAFETY: the interface of a frame that is held.
            unsafe { access.GetInterface()? }
        };
        let target = match &readable {
            Some(known) => known.clone(),
            None => {
                let new = readable_like(&device, &texture)?;
                readable = Some(new.clone());
                new
            }
        };
        // SAFETY: both textures are held and of one size; what is mapped is
        // read before it is given back, within its rows.
        let differs = unsafe {
            context.CopyResource(&target, &texture);
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            context.Map(&target, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
            let stride = mapped.RowPitch as usize;
            let bytes = std::slice::from_raw_parts(
                mapped.pData.cast::<u8>(),
                stride * (size.Height as usize - 1) + size.Width as usize * 4,
            );
            let differs = shown.show(bytes, stride, &[], &[shown.whole()]);
            context.Unmap(&target, 0);
            differs
        };
        let _ = frame.Close();
        if differs {
            screen.ring();
        }
        let frame = Duration::from_secs(1) / locked(manners).max_fps.max(1);
        if let Some(rest) = frame.checked_sub(began.elapsed()) {
            std::thread::sleep(rest.min(Duration::from_millis(100)));
        }
    }
    Ok(())
}

/// A texture as large as that one, which the processor can read.
fn readable_like(device: &ID3D11Device, texture: &ID3D11Texture2D) -> Result<ID3D11Texture2D> {
    let mut desc = D3D11_TEXTURE2D_DESC::default();
    let mut made = None;
    // SAFETY: structures that live through the calls.
    unsafe {
        texture.GetDesc(&mut desc);
        desc.Usage = D3D11_USAGE_STAGING;
        desc.BindFlags = 0;
        desc.MiscFlags = 0;
        desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
        device.CreateTexture2D(&desc, None, Some(&mut made))?;
    }
    made.ok_or_else(|| anyhow!("no texture"))
}

/// The keyboard and the mouse, for one window.
struct Hands {
    window: u64,
    sent: Sent,
    /// Where the viewer's pointer is, in the window.
    pointed: (i32, i32),
    /// It was asked for another size, and floats since where it was tiled.
    floats: Option<Option<Floats>>,
}

impl Hands {
    fn is_in_front(&self) -> bool {
        // SAFETY: no arguments.
        self.is_its(unsafe { GetForegroundWindow() })
    }

    /// Whether that is the window, or a dialog or menu of it.
    fn is_its(&self, hwnd: HWND) -> bool {
        // SAFETY: a window that may be gone, or none.
        !hwnd.is_invalid() && unsafe { GetAncestor(hwnd, GA_ROOTOWNER) } == handle(self.window)
    }

    /// Bring the window to the front, so that what is sent reaches it. What
    /// would reach another window is not sent at all.
    fn comes_to_front(&self) -> bool {
        if self.is_in_front() {
            return true;
        }
        // (Windows gives the foreground to who got the last input: a move by
        // nothing of our own.)
        super::input::wake_displays();
        // SAFETY: a window that may be gone, which only makes it fail.
        let _ = unsafe { SetForegroundWindow(handle(self.window)) };
        let began = Instant::now();
        while began.elapsed() < Duration::from_millis(200) {
            if self.is_in_front() {
                return true;
            }
            // (Windows brings it to the front in its own time and does not say when.)
            std::thread::sleep(Duration::from_millis(5));
        }
        log::debug!("Windows did not bring the window to the front");
        false
    }
}

impl Input for Hands {
    fn key(&mut self, key: Key, down: bool) {
        // (What is held is let go of wherever the front is.)
        if !down || self.comes_to_front() {
            self.sent.key(key, down);
        }
    }

    fn point(&mut self, _: &Layout, x: i32, y: i32) {
        self.pointed = (x, y);
        // (Moved over it only while it is in front: else the pointer of
        // whoever sits here would run about over other windows.)
        if !self.is_in_front() {
            return;
        }
        self.place();
    }

    fn button(&mut self, button: u8, down: bool) {
        if !down {
            self.sent.button(button, false);
            return;
        }
        if !self.comes_to_front() {
            return;
        }
        // (Only now is the pointer brought there. Something may still lie
        // over the place, a window that is always on top: that is not
        // what the viewer sees, and is not pressed.)
        if self.place().is_some_and(|at| self.is_its(at)) {
            self.sent.button(button, true);
        }
    }

    fn copy(&mut self, text: &str) {
        self.sent.copy(text);
    }

    fn let_go(&mut self) {
        self.sent.let_go();
    }

    fn resize(&mut self, width: i32, height: i32) -> bool {
        let hwnd = handle(self.window);
        // (gevrek here would put a tiled window back at once. Its number for
        // a window has Windows' own in its lower half.)
        let window = self.window as u32;
        self.floats
            .get_or_insert_with(|| Floats::begin(|id| id as u32 == window));
        let (Some(seen), mut whole) = (seen(hwnd), RECT::default()) else {
            return false;
        };
        // SAFETY: a rectangle is filled; the rest are plain values. (Not
        // waited for: a program that hangs does not hold this up.)
        unsafe {
            if GetWindowRect(hwnd, &mut whole).is_err() {
                return false;
            }
            // The border that is not seen comes on top.
            let around = |whole: i32, seen: i32| (whole - seen).clamp(0, 64);
            SetWindowPos(
                hwnd,
                None,
                0,
                0,
                width.max(1) + around(whole.right - whole.left, seen.right - seen.left),
                height.max(1) + around(whole.bottom - whole.top, seen.bottom - seen.top),
                SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS,
            )
            .is_ok()
        }
    }
}

impl Hands {
    /// The pointer to where the viewer has it; the window that is there.
    fn place(&mut self) -> Option<HWND> {
        let seen = seen(handle(self.window))?;
        let (x, y) = self.pointed;
        let x = seen.left + x.clamp(0, (seen.right - seen.left - 1).max(0));
        let y = seen.top + y.clamp(0, (seen.bottom - seen.top - 1).max(0));
        // SAFETY: constants and plain values.
        unsafe {
            let left = GetSystemMetrics(SM_XVIRTUALSCREEN);
            let top = GetSystemMetrics(SM_YVIRTUALSCREEN);
            self.sent.point(&Layout::default(), x - left, y - top);
            Some(WindowFromPoint(POINT { x, y }))
        }
    }
}
