//! What a workspace larger than the display can count on from Windows
//! (the roadmap's 3.1), tried with windows of this program's own:
//!
//! 1. Is the live picture (DWM thumbnail) of a window kept up to date while
//!    the window is off the screen, cloaked or hidden?
//! 2. How long does it take to move many windows at once, and how long to
//!    move as many pictures?
//! 3. How far away can a window be put?
//!
//! `cargo run --release -p gevrek-win32 --example space_trial`
//!
//! It takes about fifteen seconds. One small window is seen meanwhile, at
//! the bottom right of the last display; the others are off the screen.
//! None takes the keyboard, and gevrek does not manage any of them. With
//! `seen` the windows of the second part are moved over that display, to be
//! watched. No other program's window is touched.
//!
//! What it said on 2027-01-01 (Windows 11, build 26300, 120 Hz, a fast
//! machine), to be read beside a run of one's own:
//!
//! - A window that draws by a flip chain stays live everywhere but where it
//!   is hidden (`SW_HIDE`). One that draws by GDI is live only on a display,
//!   unless it is layered (`WS_EX_LAYERED`, as with an alpha of 0): then off
//!   the screen too. Another program's window cannot be cloaked.
//! - 24 windows move in one batch in 4 ms of a frame's 8, none late; as many
//!   pictures in 0.6 ms. A batch waits for every program in it: with ones
//!   that answered once a frame only, it took 400 ms. Told and not waited
//!   for, about one frame in fifteen came late.
//! - No window is put further than 32767 from the origin.

#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
fn main() -> windows::core::Result<()> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    match arguments.first().map(String::as_str) {
        Some("subjects") => trial::subjects(&arguments[1..]),
        first => trial::run(first == Some("seen")),
    }
}

#[cfg(windows)]
mod trial {
    use std::io::{BufRead, BufReader};
    use std::process::{Child, Command, Stdio};
    use std::time::{Duration, Instant};
    use windows::core::{w, Interface, Result, BOOL, PCWSTR};
    use windows::Win32::Foundation::*;
    use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
    use windows::Win32::Graphics::Direct3D11::*;
    use windows::Win32::Graphics::Dwm::*;
    use windows::Win32::Graphics::Dxgi::Common::*;
    use windows::Win32::Graphics::Dxgi::*;
    use windows::Win32::Graphics::Gdi::*;
    use windows::Win32::UI::HiDpi::*;
    use windows::Win32::UI::WindowsAndMessaging::*;

    const CLASS: PCWSTR = w!("Gevrek_BorderTrial");
    const CLOAK: u32 = WM_APP + 1;
    const OFF: i32 = -20_000;
    const SIZE: (i32, i32) = (1280, 800);

    /// # Safety
    /// Called by Windows alone, on the thread that made the window.
    unsafe extern "system" fn proc(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        if message == CLOAK {
            let on = BOOL::from(w.0 != 0);
            let set = DwmSetWindowAttribute(window, DWMWA_CLOAK, (&on as *const BOOL).cast(), 4);
            if let Err(error) = set {
                eprintln!("cloak: {error}");
            }
            return LRESULT(0);
        }
        DefWindowProcW(window, message, w, l)
    }

    fn window(x: i32, y: i32, (width, height): (i32, i32), more: WINDOW_EX_STYLE) -> Result<HWND> {
        // SAFETY: a plain class and a plain window of this program's own.
        unsafe {
            let class = WNDCLASSW {
                lpfnWndProc: Some(proc),
                lpszClassName: CLASS,
                ..Default::default()
            };
            RegisterClassW(&class);
            let style = WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | more;
            let made = CreateWindowExW(
                style,
                CLASS,
                w!(""),
                WS_POPUP,
                x,
                y,
                width,
                height,
                None,
                None,
                None,
                None,
            )?;
            let _ = ShowWindow(made, SW_SHOWNOACTIVATE);
            Ok(made)
        }
    }

    fn messages() {
        // SAFETY: the messages of this thread's own windows.
        unsafe {
            let mut message = MSG::default();
            while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&message);
            }
        }
    }

    /// The colour of a picture's n-th frame.
    fn shade(frame: u32) -> u8 {
        (frame.wrapping_mul(67) % 256) as u8
    }

    struct Drawn {
        window: HWND,
        chain: Option<(IDXGISwapChain1, ID3D11RenderTargetView)>,
    }

    /// Another program: windows that draw a new colour all the time, as GDI
    /// does or as a game and a browser do (a flip chain).
    pub fn subjects(arguments: &[String]) -> Result<()> {
        let gpu = arguments[0] == "gpu";
        let count: i32 = arguments[1].parse().unwrap();
        let (x, y): (i32, i32) = (arguments[2].parse().unwrap(), arguments[3].parse().unwrap());
        let side: i32 = arguments[4].parse().unwrap();
        let size = if side > 0 { (side, side) } else { SIZE };
        // SAFETY: windows, device and chains are all this program's own, and
        // used on this thread alone.
        unsafe {
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let (mut device, mut context) = (None, None);
            if gpu {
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
            }
            let mut all = Vec::new();
            for at in 0..count {
                let top = if side > 0 {
                    WS_EX_TOPMOST
                } else {
                    WINDOW_EX_STYLE(0)
                };
                let window = window(x + at * 40, y + at * 40, size, top)?;
                let chain = match &device {
                    None => None,
                    Some(device) => {
                        let adapter = device.cast::<IDXGIDevice>()?.GetAdapter()?;
                        let factory: IDXGIFactory2 = adapter.GetParent()?;
                        let wanted = DXGI_SWAP_CHAIN_DESC1 {
                            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                            SampleDesc: DXGI_SAMPLE_DESC {
                                Count: 1,
                                Quality: 0,
                            },
                            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                            BufferCount: 2,
                            SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
                            ..Default::default()
                        };
                        let chain =
                            factory.CreateSwapChainForHwnd(device, window, &wanted, None, None)?;
                        let buffer: ID3D11Texture2D = chain.GetBuffer(0)?;
                        let mut view = None;
                        device.CreateRenderTargetView(&buffer, None, Some(&mut view))?;
                        Some((chain, view.unwrap()))
                    }
                };
                println!("{}", window.0 as isize);
                all.push(Drawn { window, chain });
            }
            println!("ready");
            // (The one that started this ends it; should that fail, it
            // ends by itself.)
            let begun = Instant::now();
            let mut frame = 0u32;
            let mut unseen = false;
            let mut drawn = Instant::now();
            while begun.elapsed() < Duration::from_secs(40) {
                // (Told of a move it answers at once, as a program does
                // that is not busy, and draws every 8 ms.)
                messages();
                let rest = Duration::from_millis(8).saturating_sub(drawn.elapsed());
                if !rest.is_zero() {
                    let rest = rest.as_millis().max(1) as u32;
                    MsgWaitForMultipleObjects(None, false, rest, QS_ALLINPUT);
                    continue;
                }
                drawn = Instant::now();
                frame += 1;
                let value = shade(frame);
                for one in &all {
                    if let (Some((chain, view)), Some(context)) = (&one.chain, &context) {
                        let colour = [value as f32 / 255.0, 0.2, 0.2, 1.0];
                        context.OMSetRenderTargets(Some(&[Some(view.clone())]), None);
                        context.ClearRenderTargetView(view, &colour);
                        let told = chain.Present(0, DXGI_PRESENT(0));
                        if told == DXGI_STATUS_OCCLUDED && !unseen {
                            unseen = true;
                            eprintln!("  (the flip chain was told that nobody sees it)");
                        }
                    } else {
                        let to = GetDC(Some(one.window));
                        let brush = CreateSolidBrush(COLORREF(value as u32 | 0x0033_3300));
                        let room = RECT {
                            left: 0,
                            top: 0,
                            right: size.0,
                            bottom: size.1,
                        };
                        FillRect(to, &room, brush);
                        let _ = DeleteObject(brush.into());
                        ReleaseDC(Some(one.window), to);
                    }
                }
            }
        }
        Ok(())
    }

    struct Others(Child, Vec<HWND>);

    impl Drop for Others {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    fn others(kind: &str, count: i32, x: i32, y: i32, side: i32) -> Others {
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["subjects", kind])
            .args([count, x, y, side].map(|number| number.to_string()))
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let lines = BufReader::new(child.stdout.take().unwrap()).lines();
        let windows = lines
            .map_while(|line| line.ok()?.parse::<isize>().ok())
            .map(|id| HWND(id as *mut _))
            .collect();
        Others(child, windows)
    }

    fn picture(host: HWND, of: HWND) -> Result<isize> {
        // SAFETY: a picture of one window in another, both there.
        unsafe { DwmRegisterThumbnail(host, of) }
    }

    fn place(picture: isize, to: RECT) -> Result<()> {
        let how = DWM_THUMBNAIL_PROPERTIES {
            dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE | DWM_TNP_OPACITY,
            rcDestination: to,
            opacity: 255,
            fVisible: true.into(),
            ..Default::default()
        };
        // SAFETY: the picture is this program's own.
        unsafe { DwmUpdateThumbnailProperties(picture, &how) }
    }

    /// How often the middle of each cell of the host changes, a second, as
    /// it is read from the screen.
    fn changes(host: HWND, cells: &[RECT]) -> Vec<f32> {
        // SAFETY: this program's own window is copied from the screen into a
        // bitmap of its own.
        unsafe {
            let mut at = RECT::default();
            let _ = GetWindowRect(host, &mut at);
            let (width, height) = (at.right - at.left, at.bottom - at.top);
            let screen = GetDC(None);
            let memory = CreateCompatibleDC(Some(screen));
            let bitmap = CreateCompatibleBitmap(screen, width, height);
            let before = SelectObject(memory, bitmap.into());
            let mut last = vec![u32::MAX; cells.len()];
            let mut seen = vec![0u32; cells.len()];
            let begun = Instant::now();
            while begun.elapsed() < Duration::from_millis(1500) {
                messages();
                let _ = BitBlt(
                    memory,
                    0,
                    0,
                    width,
                    height,
                    Some(screen),
                    at.left,
                    at.top,
                    SRCCOPY,
                );
                for (cell, (last, seen)) in cells.iter().zip(last.iter_mut().zip(&mut seen)) {
                    let (x, y) = ((cell.left + cell.right) / 2, (cell.top + cell.bottom) / 2);
                    let now = GetPixel(memory, x, y).0;
                    if *last != now {
                        *seen += 1;
                        *last = now;
                    }
                }
                let _ = DwmFlush();
            }
            SelectObject(memory, before);
            let _ = DeleteObject(bitmap.into());
            let _ = DeleteDC(memory);
            ReleaseDC(None, screen);
            let time = begun.elapsed().as_secs_f32();
            seen.iter().map(|seen| (*seen - 1) as f32 / time).collect()
        }
    }

    /// Do something once a frame for two seconds: how long it took, and how
    /// many frames were missed.
    fn paced(name: &str, mut act: impl FnMut(i32)) {
        let (mut took, mut between) = (Vec::new(), Vec::new());
        let begun = Instant::now();
        let mut last: Option<Instant> = None;
        while begun.elapsed() < Duration::from_secs(2) {
            messages();
            let start = Instant::now();
            act((begun.elapsed().as_secs_f32() * 600.0) as i32);
            took.push(start.elapsed().as_secs_f32() * 1000.0);
            // SAFETY: waits for the compositor's next frame.
            let _ = unsafe { DwmFlush() };
            if let Some(last) = last.replace(Instant::now()) {
                between.push(last.elapsed().as_secs_f32() * 1000.0);
            }
        }
        for times in [&mut took, &mut between] {
            times.sort_by(f32::total_cmp);
        }
        let part = |times: &[f32], of: f32| times[((times.len() - 1) as f32 * of) as usize];
        let usual = part(&between, 0.5);
        let missed = between.iter().filter(|time| **time > usual * 1.5).count();
        println!(
            "  {name}: {:.2} ms usually, {:.2} ms in the slowest twentieth, {:.2} ms at most; \
             a frame each {usual:.1} ms, {missed} of {} late",
            part(&took, 0.5),
            part(&took, 0.95),
            part(&took, 1.0),
            between.len(),
        );
    }

    pub fn run(seen: bool) -> Result<()> {
        // SAFETY: a plain wish about this program's own windows.
        unsafe {
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        }
        // SAFETY: plain questions.
        let (right, bottom) = unsafe {
            let x = GetSystemMetrics(SM_XVIRTUALSCREEN) + GetSystemMetrics(SM_CXVIRTUALSCREEN);
            let y = GetSystemMetrics(SM_YVIRTUALSCREEN) + GetSystemMetrics(SM_CYVIRTUALSCREEN);
            (x, y)
        };
        let host = window(right - 420, bottom - 260, (360, 160), WS_EX_TOPMOST)?;
        let cells: Vec<RECT> = (0..3)
            .map(|at| RECT {
                left: 10 + at * 115,
                top: 10,
                right: 10 + at * 115 + 105,
                bottom: 150,
            })
            .collect();

        println!("1. Pictures a second (read from the screen), by where the window is");
        let beside = others("gdi", 1, right - 52, bottom - 260, 40);
        let gdi = others("gdi", 1, OFF, OFF, 0);
        let gpu = others("gpu", 1, OFF, OFF, 0);
        let windows = [beside.1[0], gdi.1[0], gpu.1[0]];
        let pictures: Vec<isize> = windows
            .iter()
            .map(|of| picture(host, *of))
            .collect::<Result<_>>()?;
        for (picture, cell) in pictures.iter().zip(&cells) {
            place(*picture, *cell)?;
        }
        std::thread::sleep(Duration::from_millis(500));
        let tell = |name: &str| {
            let found = changes(host, &cells);
            println!(
                "  {name}: GDI {:.0}, flip chain {:.0} (one in sight: {:.0})",
                found[1], found[2], found[0]
            );
        };
        tell("off the screen");
        let cloak = |on: usize| {
            for window in &windows[1..] {
                // SAFETY: a message to this trial's own windows.
                let _ = unsafe { PostMessageW(Some(*window), CLOAK, WPARAM(on), LPARAM(0)) };
            }
            std::thread::sleep(Duration::from_millis(300));
        };
        let go = |x: i32, y: i32| {
            for window in &windows[1..] {
                // SAFETY: this trial's own windows.
                let _ = unsafe {
                    SetWindowPos(
                        *window,
                        None,
                        x,
                        y,
                        0,
                        0,
                        SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                    )
                };
            }
            std::thread::sleep(Duration::from_millis(300));
        };
        cloak(1);
        tell("off the screen and cloaked");
        // (Cloaked they are not seen on the display either.)
        go(right - SIZE.0, bottom - SIZE.1);
        tell("on the display, cloaked");
        go(right - 1, bottom - 1);
        tell("all but one pixel off it, cloaked");
        go(OFF, OFF);
        cloak(0);
        // What gevrek can do itself to another program's window.
        for window in &windows[1..] {
            // SAFETY: this trial's own windows, in its other programs.
            unsafe {
                let on = BOOL::from(true);
                let set =
                    DwmSetWindowAttribute(*window, DWMWA_CLOAK, (&on as *const BOOL).cast(), 4);
                println!(
                    "  (cloaked from another program: {})",
                    match set {
                        Ok(()) => "taken".to_string(),
                        Err(error) => error.message(),
                    }
                );
                let style = GetWindowLongW(*window, GWL_EXSTYLE) | WS_EX_LAYERED.0 as i32;
                SetWindowLongW(*window, GWL_EXSTYLE, style | WS_EX_TRANSPARENT.0 as i32);
                SetLayeredWindowAttributes(*window, COLORREF(0), 0, LWA_ALPHA)?;
            }
        }
        go(right - SIZE.0, bottom - SIZE.1);
        tell("on the display, let through wholly (alpha 0)");
        go(OFF, OFF);
        let show = |how: SHOW_WINDOW_CMD| {
            for window in &windows[1..] {
                // SAFETY: as above.
                let _ = unsafe { ShowWindow(*window, how) };
            }
            std::thread::sleep(Duration::from_millis(300));
        };
        show(SW_HIDE);
        tell("hidden (SW_HIDE)");
        show(SW_SHOWNOACTIVATE);
        tell("off the screen again");

        println!("2. Moving 24 windows of 1280 x 800 of four programs, once a frame");
        drop((beside, gdi, gpu));
        let (x, y) = if seen {
            (right - 2400, bottom - 1400)
        } else {
            (OFF, OFF)
        };
        let many: Vec<Others> = (0..4)
            .map(|at| others(if at % 2 == 0 { "gdi" } else { "gpu" }, 6, x, y, 0))
            .collect();
        let all: Vec<HWND> = many.iter().flat_map(|one| one.1.iter().copied()).collect();
        let flags = SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOSIZE;
        // SAFETY: only this trial's own windows are moved.
        unsafe {
            paced("nothing moved", |_| {});
            paced("in one batch", |step| {
                let mut batch = BeginDeferWindowPos(all.len() as i32).unwrap();
                for (at, window) in all.iter().enumerate() {
                    let at = at as i32 * 30;
                    batch = DeferWindowPos(
                        batch,
                        *window,
                        None,
                        x + at + step % 600,
                        y + at,
                        0,
                        0,
                        flags,
                    )
                    .unwrap();
                }
                let _ = EndDeferWindowPos(batch);
            });
            paced("each told and not waited for", |step| {
                for (at, window) in all.iter().enumerate() {
                    let at = at as i32 * 30;
                    let flags = flags | SWP_ASYNCWINDOWPOS;
                    let _ = SetWindowPos(*window, None, x + at + step % 600, y + at, 0, 0, flags);
                }
            });
        }
        let pictures: Vec<isize> = all
            .iter()
            .map(|of| picture(host, *of))
            .collect::<Result<_>>()?;
        paced("their pictures instead", |step| {
            for (at, picture) in pictures.iter().enumerate() {
                let at = at as i32 * 9 + step % 120;
                let _ = place(
                    *picture,
                    RECT {
                        left: at,
                        top: 20,
                        right: at + 80,
                        bottom: 70,
                    },
                );
            }
        });

        println!("3. Where a window is after it was put there");
        for far in [30_000, 32_767, 40_000, 100_000, 1_000_000] {
            // SAFETY: as above.
            unsafe {
                let put = SetWindowPos(all[0], None, far, OFF, 0, 0, flags);
                let mut at = RECT::default();
                let _ = GetWindowRect(all[0], &mut at);
                println!(
                    "  {far}: {} ({})",
                    at.left,
                    if put.is_ok() { "taken" } else { "refused" }
                );
            }
        }
        Ok(())
    }
}
