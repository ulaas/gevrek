//! The program itself, asked for a window from another machine: which there
//! are, one's picture, another size of it, and that it closes. The window is
//! the test's own and hidden from the start (cloaked, as gevrek hides those of
//! a workspace out of sight), so nothing is seen on the desktop this runs on.

#![cfg(windows)]
#![allow(clippy::undocumented_unsafe_blocks)]

mod viewer;

use gevrek_model::remote::{RemoteAsk, RemoteTell, RemoteWindow};
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;
use viewer::*;
use windows::core::w;
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_CLOAK};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateSolidBrush, DeleteObject, EndPaint, FillRect, PAINTSTRUCT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;

const PASSWORD: &str = "a good password";
/// (Of a kind the gevrek that runs here leaves alone.)
const CLASS: windows::core::PCWSTR = w!("Gevrek_WindowRemoteTest");
const COLOUR: u32 = 0x0040_a0e0;

/// What the window got of the keyboard and the mouse.
static HEARD: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

unsafe extern "system" fn window(hwnd: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match message {
        WM_PAINT => {
            let mut paint = PAINTSTRUCT::default();
            let dc = BeginPaint(hwnd, &mut paint);
            let mut rect = RECT::default();
            let _ = GetClientRect(hwnd, &mut rect);
            // (Windows has red last.)
            let brush = CreateSolidBrush(COLORREF(COLOUR.swap_bytes() >> 8));
            FillRect(dc, &rect, brush);
            let _ = DeleteObject(brush.into());
            let _ = EndPaint(hwnd, &paint);
            LRESULT(0)
        }
        WM_LBUTTONDOWN | WM_LBUTTONUP => {
            let (x, y) = (l.0 as i16, (l.0 >> 16) as i16);
            let what = if message == WM_LBUTTONDOWN {
                "down"
            } else {
                "up"
            };
            HEARD.lock().unwrap().push(format!("{what} {x} {y}"));
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let turned = (w.0 >> 16) as i16;
            HEARD.lock().unwrap().push(format!("wheel {turned}"));
            LRESULT(0)
        }
        WM_CHAR => {
            let letter = char::from_u32(w.0 as u32).unwrap_or('?');
            HEARD.lock().unwrap().push(format!("letter {letter:?}"));
            LRESULT(0)
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, message, w, l),
    }
}

fn open_window(title: &'static str, seen: bool) -> std::thread::JoinHandle<()> {
    let (made, is_made) = mpsc::channel();
    let thread = std::thread::spawn(move || unsafe {
        let instance: HINSTANCE = GetModuleHandleW(None).unwrap().into();
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(window),
            hInstance: instance,
            lpszClassName: CLASS,
            ..Default::default()
        });
        let hwnd = CreateWindowExW(
            if seen {
                WS_EX_APPWINDOW | WS_EX_TOOLWINDOW
            } else {
                WS_EX_APPWINDOW | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE
            },
            CLASS,
            &windows::core::HSTRING::from(title),
            WS_POPUP,
            60,
            60,
            320,
            200,
            None,
            None,
            Some(instance),
            None,
        )
        .unwrap();
        let hidden = windows::core::BOOL::from(!seen);
        DwmSetWindowAttribute(hwnd, DWMWA_CLOAK, (&raw const hidden).cast(), 4).unwrap();
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        made.send(()).unwrap();
        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    });
    is_made.recv().unwrap();
    thread
}

struct Server(Child, std::path::PathBuf);

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
        let _ = std::fs::remove_dir_all(&self.1);
    }
}

impl Server {
    fn start(port: u16) -> Self {
        let folder = std::env::temp_dir().join(format!("gevrek-remote-windows-{port}"));
        let program = || {
            let mut program = Command::new(env!("CARGO_BIN_EXE_gevrek-remote"));
            for name in ["STATE", "CACHE", "RUNTIME", "CONFIG"] {
                program.env(format!("GEVREK_{name}_DIR"), folder.join(name));
            }
            program.stdin(Stdio::piped()).stdout(Stdio::piped());
            program
        };
        let mut setting = program().arg("--set-password").spawn().unwrap();
        writeln!(setting.stdin.take().unwrap(), "{PASSWORD}").unwrap();
        assert!(setting.wait().unwrap().success());
        Self(program().spawn().unwrap(), folder)
    }

    fn set(&mut self, port: u16, windows: bool) {
        let config = format!(
            "{{\"enabled\":true,\"reach\":\"this_machine\",\"port\":{port},\"windows\":{windows}}}"
        );
        writeln!(self.0.stdin.as_mut().unwrap(), "{config}").unwrap();
    }

    fn listens(&mut self) {
        let mut line = String::new();
        BufReader::new(self.0.stdout.as_mut().unwrap())
            .read_line(&mut line)
            .unwrap();
        assert!(line.contains("\"listening\""), "{line}");
    }
}

/// Hear until it tells of the test's window, or that there is none.
fn find(line: &mut Windows, title: &str) -> Option<RemoteWindow> {
    match line.hear().unwrap() {
        RemoteTell::Windows { windows } => windows.into_iter().find(|one| one.title == title),
        other => panic!("{other:?}"),
    }
}

/// (The first pictures may be from before the window was drawn: after each,
/// what changes is asked for.)
fn until_all(viewer: &mut Viewer) {
    let began = std::time::Instant::now();
    while !viewer.pixels.iter().all(|pixel| *pixel == COLOUR) {
        assert!(began.elapsed() < Duration::from_secs(15), "no picture");
        if let Some(Event::Update(_)) = viewer.next(Duration::from_secs(1)).unwrap() {
            viewer.ask(true).unwrap();
        }
    }
}

#[test]
fn a_hidden_window_is_listed_shown_resized_and_closed() {
    const TITLE: &str = "gevrek remote window test";
    const PORT: u16 = 5987;
    let address = format!("127.0.0.1:{PORT}");
    let window = open_window(TITLE, false);
    let mut server = Server::start(PORT);
    server.set(PORT, true);
    server.listens();

    let mut list = Windows::connect(&address, PASSWORD).unwrap();
    let found = find(&mut list, TITLE).expect("the window is listed");
    assert_eq!((found.width, found.height), (320, 200));

    let name = format!("gevrek-window:{}", found.window);
    let mut viewer = Viewer::connect_as(&address, &name, PASSWORD).unwrap();
    assert_eq!((viewer.width, viewer.height), (320, 200));
    assert_eq!(viewer.name, TITLE);
    viewer
        .can(&[TIGHT, DESKTOP_SIZE, SCREENS, DESKTOP_NAME])
        .unwrap();
    viewer.ask(false).unwrap();
    until_all(&mut viewer);

    // Its title goes along when it changes.
    unsafe { SetWindowTextW(HWND(found.window as usize as *mut _), w!("another page")) }.unwrap();
    viewer.ask(true).unwrap();
    viewer
        .until("the new title", |viewer, _| viewer.name == "another page")
        .unwrap();
    unsafe {
        SetWindowTextW(
            HWND(found.window as usize as *mut _),
            &windows::core::HSTRING::from(TITLE),
        )
    }
    .unwrap();
    viewer.ask(true).unwrap();
    viewer
        .until("the old title", |viewer, _| viewer.name == TITLE)
        .unwrap();

    viewer.ask_size(500, 300).unwrap();
    viewer.ask(true).unwrap();
    viewer
        .until("the new size", |viewer, _| {
            (viewer.width, viewer.height) == (500, 300)
        })
        .unwrap();
    viewer.ask(false).unwrap();
    until_all(&mut viewer);

    // It closes, and then its pictures end and it is off the list.
    let close = RemoteAsk::Close {
        window: found.window,
    };
    list.ask(&close).unwrap();
    window.join().unwrap();
    while find(&mut list, TITLE).is_some() {}
    let ended = viewer.watch(Duration::from_secs(3));
    assert!(ended.is_err(), "its pictures end");
    list.ask(&close).unwrap();
    loop {
        match list.hear().unwrap() {
            RemoteTell::Refused { why } => break assert_eq!(why, "That window is gone"),
            _ => continue,
        }
    }

    // Switched off, whoever is connected goes and nobody comes in.
    server.set(PORT, false);
    while list.hear().is_ok() {}
    assert!(Windows::connect(&address, PASSWORD).is_err());
    assert!(Viewer::connect_as(&address, &name, PASSWORD).is_err());
    soon(|| Viewer::connect(&address, PASSWORD, SignIn::Encrypted));
}

/// (Who left is off the list a moment later.)
fn soon<T>(come: impl Fn() -> anyhow::Result<T>) -> T {
    let began = std::time::Instant::now();
    loop {
        match come() {
            Ok(came) => return came,
            Err(error) => assert!(began.elapsed() < Duration::from_secs(5), "{error:#}"),
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// The whole desktop or windows of it: the first that comes decides, until
/// nobody is connected.
#[test]
fn the_desktop_and_windows_are_not_shown_at_once() {
    const PORT: u16 = 5988;
    let address = format!("127.0.0.1:{PORT}");
    let mut server = Server::start(PORT);
    server.set(PORT, true);
    server.listens();
    let desktop = || Viewer::connect(&address, PASSWORD, SignIn::Encrypted);
    let windows = || Windows::connect(&address, PASSWORD);
    let first = windows().unwrap();
    let second = windows().unwrap();
    assert!(desktop().is_err());
    drop(first);
    std::thread::sleep(Duration::from_millis(600));
    assert!(desktop().is_err(), "one is there still");
    drop(second);

    let first = soon(desktop);
    let second = desktop().unwrap();
    assert!(windows().is_err());
    assert!(Viewer::connect_as(&address, "gevrek-window:1", PASSWORD).is_err());
    drop((first, second));
    soon(windows);
}

/// A machine is given a key, and is renamed, switched off, disconnected,
/// blocked and removed here: each is felt at once, also by who is connected.
#[test]
fn a_client_comes_by_its_key_until_it_is_refused() {
    use gevrek_system::remote_clients::{change, read};
    const PORT: u16 = 5989;
    let address = format!("127.0.0.1:{PORT}");
    let mut server = Server::start(PORT);
    // (The server's list, as the studio beside it has it.)
    std::env::set_var("GEVREK_STATE_DIR", server.1.join("STATE"));
    server.set(PORT, true);
    server.listens();
    let ends = |line: &mut Windows| while line.hear().is_ok() {};
    let refused = |key: &str| match Windows::connect(&address, key) {
        Ok(_) => panic!("it is let in"),
        Err(error) => format!("{error:#}"),
    };

    let mut line = Windows::connect(&address, PASSWORD).unwrap();
    let ask = |line: &mut Windows, ask: &RemoteAsk| {
        line.ask(ask).unwrap();
        loop {
            match line.hear().unwrap() {
                RemoteTell::Windows { .. } => continue,
                answer => break answer,
            }
        }
    };
    let introduce = RemoteAsk::Introduce {
        name: "laptop".to_string(),
        before: None,
    };
    let RemoteTell::Introduced { key } = ask(&mut line, &introduce) else {
        panic!("no key")
    };
    drop(line);
    let mut line = Windows::connect(&address, &key).unwrap();
    assert_eq!(read().clients[0].name, "laptop");
    // (Its key is for windows alone.)
    assert!(Viewer::connect_as(&address, "anna", &key).is_err());

    let off = |off| change(|book| book.clients[0].off = off).unwrap();
    off(true);
    ends(&mut line);
    assert!(refused(&key).contains("switched off there"));
    off(false);
    let mut line = Windows::connect(&address, &key).unwrap();

    // Another password is nothing to one that has a key.
    let mut by_password = Windows::connect(&address, PASSWORD).unwrap();
    let kept = server.1.join("STATE/remote/password");
    let bytes = std::fs::read(&kept).unwrap();
    std::thread::sleep(Duration::from_millis(50));
    std::fs::write(&kept, bytes).unwrap();
    ends(&mut by_password);
    line.ask(&RemoteAsk::Programs).unwrap();
    while !matches!(line.hear().unwrap(), RemoteTell::Programs { .. }) {}

    // Disconnected, it does not come back by itself at once.
    change(|book| book.dismissed = (0..100).collect()).unwrap();
    ends(&mut line);
    assert!(refused(&key).contains("disconnected there"));
    assert!(Windows::connect(&address, PASSWORD).is_ok(), "another may");
    soon(|| match read().dismissed.len() {
        0 => Ok(()),
        _ => anyhow::bail!("it is still to be done"),
    });

    change(|book| book.blocked.push("127.0.0.1".to_string())).unwrap();
    assert!(refused(PASSWORD).contains("blocked there"));
    change(|book| book.blocked.clear()).unwrap();

    // Added again with the key it had, and then it leaves.
    let mut line = Windows::connect(&address, PASSWORD).unwrap();
    let introduce = RemoteAsk::Introduce {
        name: "laptop".to_string(),
        before: Some(key.clone()),
    };
    let RemoteTell::Introduced { key: other } = ask(&mut line, &introduce) else {
        panic!("no key")
    };
    assert_eq!(read().clients.len(), 1);
    assert!(refused(&key).contains("removed there"));
    let mut line = Windows::connect(&address, &other).unwrap();
    assert_eq!(ask(&mut line, &RemoteAsk::Leave), RemoteTell::Left);
    assert!(refused(&other).contains("removed there"));
    assert!(read().clients.is_empty());
}

/// Typed into and pressed from afar. It takes the keyboard and the pointer of
/// whoever sits at the machine for a moment, and gives them back.
#[test]
#[ignore = "takes the keyboard and the pointer of the desktop for a few seconds"]
fn a_window_is_typed_into_and_pressed() {
    const TITLE: &str = "gevrek remote input test";
    const PORT: u16 = 5986;
    struct Before(HWND, POINT);
    impl Drop for Before {
        fn drop(&mut self) {
            unsafe {
                let _ = SetForegroundWindow(self.0);
                let _ = SetCursorPos(self.1.x, self.1.y);
            }
        }
    }
    let address = format!("127.0.0.1:{PORT}");
    let mut server = Server::start(PORT);
    server.set(PORT, true);
    server.listens();
    let mut at = POINT::default();
    unsafe { GetCursorPos(&mut at) }.unwrap();
    let _before = Before(unsafe { GetForegroundWindow() }, at);
    let window = open_window(TITLE, true);
    let mut list = Windows::connect(&address, PASSWORD).unwrap();
    let found = find(&mut list, TITLE).expect("the window is listed");
    let name = format!("gevrek-window:{}", found.window);
    let mut viewer = Viewer::connect_as(&address, &name, PASSWORD).unwrap();

    viewer.point(100, 50, 0).unwrap();
    viewer.point(100, 50, 1).unwrap();
    viewer.point(100, 50, 0).unwrap();
    viewer.point(100, 50, 8).unwrap();
    viewer.point(100, 50, 0).unwrap();
    for sym in [0x61, 0x42, 0xf6, 0xff0d] {
        viewer.key(sym, true).unwrap();
        viewer.key(sym, false).unwrap();
    }
    let wanted = [
        "down 100 50",
        "up 100 50",
        "wheel 120",
        "letter 'a'",
        "letter 'B'",
        "letter 'ö'",
        "letter '\\r'",
    ];
    let began = std::time::Instant::now();
    while HEARD.lock().unwrap().len() < wanted.len() && began.elapsed() < Duration::from_secs(4) {
        std::thread::sleep(Duration::from_millis(20));
    }
    let heard = HEARD.lock().unwrap().clone();
    let close = RemoteAsk::Close {
        window: found.window,
    };
    list.ask(&close).unwrap();
    window.join().unwrap();
    assert_eq!(heard, wanted);
}
